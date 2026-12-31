//! 本机 demo 库：扫描目录里的 `.dem` 与已导出的 `replay.json`，供左栏入口挑选。
//!
//! 所有对外路径都先 `canonicalize` 再按授权目录白名单校验，避免符号链接与 `..` 穿越；
//! 返回给前端的错误只带文件名，不回显本机绝对路径。

use serde::Serialize;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// 单个回放 JSON 的字节上限（实测大回放约 14 MB，留足余量）
pub const MAX_REPLAY_BYTES: u64 = 64 * 1024 * 1024;
/// 单次目录扫描最多处理的条目数，防止超大目录拖垮命令线程
pub const MAX_SCAN_ENTRIES: usize = 4096;

/// 库里的一条候选：要么是还没导出成 replay.json 的 `.dem`，要么是已导出的回放
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibraryEntry {
    pub path: String,
    pub name: String,
    /// `demo`（待导出）或 `replay`（可直接载入）
    pub kind: String,
    pub map: Option<String>,
    pub rounds: Option<u32>,
    pub ticks: Option<u32>,
    pub bytes: u64,
}

/// 返回给前端/日志的安全标签：只保留文件名，不泄露绝对路径；非 UTF-8 不产生 U+FFFD
fn safe_label(path: &Path) -> String {
    match path.file_name().and_then(|name| name.to_str()) {
        Some(name) => name.to_string(),
        None => "<非 UTF-8 文件名>".to_string(),
    }
}

/// 路径前缀判断；Windows 路径大小写不敏感，统一按大小写无关比较各段
pub fn path_within(root: &Path, path: &Path) -> bool {
    fn component_eq(left: &OsStr, right: &OsStr) -> bool {
        #[cfg(windows)]
        {
            left.to_string_lossy()
                .eq_ignore_ascii_case(&right.to_string_lossy())
        }
        #[cfg(not(windows))]
        {
            left == right
        }
    }
    let mut root_parts = root.components();
    let mut path_parts = path.components();
    loop {
        match (root_parts.next(), path_parts.next()) {
            (None, _) => return true,
            (Some(root_part), Some(path_part)) => {
                if !component_eq(root_part.as_os_str(), path_part.as_os_str()) {
                    return false;
                }
            }
            (Some(_), None) => return false,
        }
    }
}

/// 授权库目录白名单；构造时全部 canonicalize，校验时再次 canonicalize 防止符号链接与 `..` 穿越
#[derive(Debug, Clone, Default)]
pub struct AllowedRoots {
    roots: Vec<PathBuf>,
}

impl AllowedRoots {
    pub fn new<I: IntoIterator<Item = PathBuf>>(roots: I) -> Self {
        let mut canonical = Vec::new();
        for root in roots {
            if let Ok(path) = std::fs::canonicalize(&root)
                && !canonical.contains(&path)
            {
                canonical.push(path);
            }
        }
        Self { roots: canonical }
    }

    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// `path` 必须是已经 canonicalize 过的路径
    pub fn contains(&self, path: &Path) -> bool {
        self.roots.iter().any(|root| path_within(root, path))
    }

    /// 校验外部传入路径：解析符号链接与 `..`，并要求落在白名单目录内
    pub fn validate(&self, path: &Path) -> Result<PathBuf, String> {
        if path.as_os_str().is_empty() {
            return Err("路径为空".to_string());
        }
        let canonical = std::fs::canonicalize(path)
            .map_err(|error| format!("路径不可访问（{}）：{error}", safe_label(path)))?;
        if !self.contains(&canonical) {
            return Err(format!("路径不在允许的库目录内（{}）", safe_label(path)));
        }
        Ok(canonical)
    }
}

/// Windows 已知文件夹「文档」；跟随 OneDrive / 自定义盘符重定向，失败时退回 USERPROFILE
#[cfg(windows)]
pub fn documents_dir() -> Option<PathBuf> {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // FOLDERID_DOCUMENTS = {FDD39AD0-238F-46AF-ADB4-6C85480369C7}
    const FOLDERID_DOCUMENTS: Guid = Guid {
        data1: 0xFDD3_9AD0,
        data2: 0x238F,
        data3: 0x46AF,
        data4: [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7],
    };
    unsafe extern "system" {
        fn SHGetKnownFolderPath(
            rfid: *const Guid,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
        fn CoTaskMemFree(ptr: *mut c_void);
    }

    let mut wide: *mut u16 = std::ptr::null_mut();
    let hr =
        unsafe { SHGetKnownFolderPath(&FOLDERID_DOCUMENTS, 0, std::ptr::null_mut(), &mut wide) };
    if hr != 0 || wide.is_null() {
        return std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Documents"));
    }
    let mut len = 0;
    while unsafe { *wide.add(len) } != 0 {
        len += 1;
    }
    let os = OsString::from_wide(unsafe { std::slice::from_raw_parts(wide, len) });
    unsafe { CoTaskMemFree(wide.cast::<c_void>()) };
    let dir = PathBuf::from(os);
    if dir.as_os_str().is_empty() {
        std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Documents"))
    } else {
        Some(dir)
    }
}

#[cfg(not(windows))]
pub fn documents_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_DOCUMENTS_DIR")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Documents"))
}

/// 默认库目录的纯函数形式，便于测试环境变量独占与发布构建不含编译期路径
pub fn default_dirs_with(override_dir: Option<&str>, cwd: Option<PathBuf>) -> Vec<PathBuf> {
    if let Some(dir) = override_dir.map(str::trim)
        && !dir.is_empty()
    {
        // 环境变量有效时独占整个库范围，不再叠加其他默认目录
        return vec![PathBuf::from(dir)];
    }
    let mut dirs = Vec::new();
    if let Some(documents) = documents_dir() {
        dirs.push(documents.join("CS2_TacticDeck").join("demos"));
    }
    if let Some(cwd) = cwd {
        dirs.push(cwd);
    }
    // 仅在 debug 构建补充编译期开发路径；发布构建只使用运行时目录
    #[cfg(debug_assertions)]
    {
        dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
            dirs.push(root.to_path_buf());
        }
    }
    dirs
}

/// 默认库目录：环境变量优先且独占，其次「文档/CS2_TacticDeck/demos」，最后是运行时工作目录
pub fn default_dirs() -> Vec<PathBuf> {
    let override_dir = std::env::var("TACTICDECK_DEMO_DIR").ok();
    default_dirs_with(override_dir.as_deref(), std::env::current_dir().ok())
}

/// 扫描一个目录（不递归）：`.dem` 记作待导出条目，能通过回放硬校验的 `.json` 记作可载入条目
pub fn scan_dir(dir: &Path) -> Result<Vec<LibraryEntry>, String> {
    let label = safe_label(dir);
    let canonical =
        std::fs::canonicalize(dir).map_err(|error| format!("目录不可访问（{label}）：{error}"))?;
    let entries =
        std::fs::read_dir(&canonical).map_err(|error| format!("读不了目录（{label}）：{error}"))?;
    let mut out = Vec::new();
    for item in entries {
        let item = item.map_err(|error| format!("扫描目录（{label}）失败：{error}"))?;
        let path = item.path();
        // 无法无损转为 UTF-8 的文件名直接跳过，避免列表出现打不开的幽灵条目
        if path.to_str().is_none() || path.file_name().and_then(OsStr::to_str).is_none() {
            continue;
        }
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|error| format!("读不了文件（{}）：{error}", safe_label(&path)))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        // 即使文件系统把 junction / 硬链接伪装成普通文件，也要求真实路径仍在扫描目录内
        let file_canon = std::fs::canonicalize(&path)
            .map_err(|error| format!("读不了文件（{}）：{error}", safe_label(&path)))?;
        if !path_within(&canonical, &file_canon) {
            continue;
        }
        if let Some(entry) = summarize(&file_canon) {
            out.push(entry);
            if out.len() >= MAX_SCAN_ENTRIES {
                break;
            }
        }
    }
    out.sort_by_key(|entry| entry.name.to_lowercase());
    Ok(out)
}

/// 把一个文件描述成库条目；不认识的扩展名、非 UTF-8 文件名或解析失败的回放返回 `None`
pub fn summarize(path: &Path) -> Option<LibraryEntry> {
    let name = path.file_name()?.to_str()?;
    let path_str = path.to_str()?;
    let ext = Path::new(name)
        .extension()
        .and_then(OsStr::to_str)?
        .to_ascii_lowercase();
    let bytes = std::fs::metadata(path).ok()?.len();
    let base = LibraryEntry {
        path: path_str.to_string(),
        name: name.to_string(),
        kind: "demo".to_string(),
        map: None,
        rounds: None,
        ticks: None,
        bytes,
    };
    match ext.as_str() {
        "dem" => Some(base),
        "json" => {
            if bytes > MAX_REPLAY_BYTES {
                return None;
            }
            let text = std::fs::read_to_string(path).ok()?;
            let value: serde_json::Value = serde_json::from_str(&text).ok()?;
            summarize_replay(&value, base)
        }
        _ => None,
    }
}

/// 与前端 `parseReplayPayload` 对齐的硬校验：坏回放不能标成可载入
pub fn is_valid_replay(value: &serde_json::Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(map) = object.get("map").and_then(|v| v.as_str()) else {
        return false;
    };
    if map.is_empty() {
        return false;
    }
    let Some(tick_rate) = object.get("tickRate").and_then(|v| v.as_f64()) else {
        return false;
    };
    if !tick_rate.is_finite() || tick_rate <= 0.0 {
        return false;
    }
    let Some(frames) = object.get("frames").and_then(|v| v.as_array()) else {
        return false;
    };
    let Some(rounds) = object.get("rounds").and_then(|v| v.as_array()) else {
        return false;
    };
    let Some(players) = object.get("players").and_then(|v| v.as_array()) else {
        return false;
    };
    if frames.is_empty() || rounds.is_empty() || players.is_empty() {
        return false;
    }
    for round in rounds {
        let Some(index) = round.get("index").and_then(|v| v.as_i64()) else {
            return false;
        };
        let (Some(start), Some(end)) = (
            round.get("startTick").and_then(|v| v.as_f64()),
            round.get("endTick").and_then(|v| v.as_f64()),
        ) else {
            return false;
        };
        if index < 0 || !start.is_finite() || !end.is_finite() || start > end {
            return false;
        }
    }
    for frame in frames {
        let Some(tick) = frame.get("tick").and_then(|v| v.as_i64()) else {
            return false;
        };
        if tick < 0 {
            return false;
        }
        let Some(frame_players) = frame.get("players").and_then(|v| v.as_array()) else {
            return false;
        };
        for player_frame in frame_players {
            let (Some(slot), Some(x), Some(y)) = (
                player_frame.get("slot").and_then(|v| v.as_i64()),
                player_frame.get("x").and_then(|v| v.as_f64()),
                player_frame.get("y").and_then(|v| v.as_f64()),
            ) else {
                return false;
            };
            if slot < 1 || !x.is_finite() || !y.is_finite() {
                return false;
            }
        }
    }
    let mut slots = HashSet::new();
    for player in players {
        let Some(slot) = player.get("slot").and_then(|v| v.as_i64()) else {
            return false;
        };
        if slot < 1 || !slots.insert(slot) {
            return false;
        }
    }
    true
}

/// 从解析好的 JSON 里取地图 / 回合数 / 总 tick；数字转换不静默回绕
fn summarize_replay(value: &serde_json::Value, base: LibraryEntry) -> Option<LibraryEntry> {
    if !is_valid_replay(value) {
        return None;
    }
    let frames = value.get("frames")?.as_array()?;
    let rounds = value.get("rounds")?.as_array()?;
    let map = value.get("map")?.as_str()?.to_string();
    let ticks = frames
        .last()
        .and_then(|frame| frame.get("tick"))
        .and_then(|tick| tick.as_u64())
        .and_then(|tick| u32::try_from(tick).ok());
    Some(LibraryEntry {
        kind: "replay".to_string(),
        map: Some(map),
        rounds: u32::try_from(rounds.len()).ok(),
        ticks,
        ..base
    })
}

/// 列表：白名单内按 canonical 路径去重；目录级错误直接上抛而不是吞成空列表
pub fn list(dir: Option<&Path>, roots: &AllowedRoots) -> Result<Vec<LibraryEntry>, String> {
    if let Some(dir) = dir {
        let canonical = roots.validate(dir)?;
        return scan_dir(&canonical);
    }
    if let Ok(env_dir) = std::env::var("TACTICDECK_DEMO_DIR") {
        let env_dir = env_dir.trim();
        if !env_dir.is_empty() {
            let canonical = roots
                .validate(Path::new(env_dir))
                .map_err(|error| format!("演示目录不可用：{error}"))?;
            return scan_dir(&canonical);
        }
    }
    let mut out: Vec<LibraryEntry> = Vec::new();
    for dir in default_dirs() {
        let canonical = match roots.validate(&dir) {
            Ok(path) => path,
            // 默认目录不存在属正常情况，跳过；存在但不可读则由 scan_dir 返回错误
            Err(_) => continue,
        };
        for entry in scan_dir(&canonical)? {
            if !out.iter().any(|existing| existing.path == entry.path) {
                out.push(entry);
            }
        }
    }
    out.sort_by_key(|entry| entry.name.to_lowercase());
    Ok(out)
}

/// 读一份回放；大小上限 + 与前端一致的硬校验，错误信息只带文件名
pub fn read_replay(path: &Path) -> Result<serde_json::Value, String> {
    let label = safe_label(path);
    let meta = std::fs::metadata(path).map_err(|error| format!("读不了 {label}：{error}"))?;
    if !meta.is_file() {
        return Err(format!("{label} 不是文件"));
    }
    if meta.len() > MAX_REPLAY_BYTES {
        return Err(format!(
            "{label} 超过回放大小上限（{} MiB）",
            MAX_REPLAY_BYTES / (1024 * 1024)
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|error| format!("读不了 {label}：{error}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("{label} 不是合法 JSON：{error}"))?;
    if !is_valid_replay(&value) {
        return Err(format!("{label} 不像合法的 replay.json"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tacticdeck-lib-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::canonicalize(&dir).unwrap()
    }

    fn sample_replay() -> serde_json::Value {
        serde_json::json!({
            "map": "de_mirage",
            "tickRate": 64,
            "players": [{"slot": 1}],
            "rounds": [{"index": 0, "startTick": 65, "endTick": 8971, "winner": "t"}],
            "frames": [{"tick": 72, "players": []}, {"tick": 6575, "players": []}],
            "events": []
        })
    }

    #[test]
    fn library_scan_finds_demo_and_replay() {
        let dir = temp_dir("scan");
        fs::write(dir.join("test_demo.dem"), b"fake").unwrap();
        fs::write(
            dir.join("replay.json"),
            serde_json::to_string(&sample_replay()).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("notes.txt"), b"ignore").unwrap();

        let entries = scan_dir(&dir).unwrap();
        assert_eq!(entries.len(), 2, "只认 .dem 与 replay.json：{entries:?}");
        let replay = entries
            .iter()
            .find(|entry| entry.name == "replay.json")
            .expect("应识别出 replay.json");
        assert_eq!(replay.kind, "replay");
        assert_eq!(replay.map.as_deref(), Some("de_mirage"));
        assert_eq!(replay.rounds, Some(1));
        assert_eq!(replay.ticks, Some(6575));
        let demo = entries
            .iter()
            .find(|entry| entry.name == "test_demo.dem")
            .expect("应识别出 demo");
        assert_eq!(demo.kind, "demo");
        assert_eq!(demo.map, None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn library_ignores_json_that_is_not_a_replay() {
        let dir = temp_dir("junk");
        fs::write(dir.join("package.json"), br#"{"name":"x"}"#).unwrap();
        assert!(scan_dir(&dir).unwrap().is_empty(), "普通 JSON 不应进库");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_utf8_filenames_are_skipped_instead_of_ghost_entries() {
        let dir = temp_dir("non-utf8");
        #[cfg(windows)]
        let name = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[
                b'b' as u16,
                b'a' as u16,
                b'd' as u16,
                0xD800,
                b'n' as u16,
                b'a' as u16,
                b'm' as u16,
                b'e' as u16,
                b'.' as u16,
                b'j' as u16,
                b's' as u16,
                b'o' as u16,
                b'n' as u16,
            ])
        };
        #[cfg(not(windows))]
        let name = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(b"bad\xffname.json".to_vec())
        };
        let path = dir.join(name);
        if fs::write(&path, serde_json::to_string(&sample_replay()).unwrap()).is_ok() {
            assert!(path.to_str().is_none(), "测试文件名应无法无损转为 UTF-8");
            assert!(
                summarize(&path).is_none(),
                "不得用 to_string_lossy 造出幽灵条目"
            );
            assert!(scan_dir(&dir).unwrap().is_empty(), "扫描应跳过失真路径");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_frames_or_map_is_not_a_replay() {
        let dir = temp_dir("bad-replay");
        let mut broken = sample_replay();
        broken["frames"] = serde_json::json!([]);
        fs::write(
            dir.join("empty_frames.json"),
            serde_json::to_string(&broken).unwrap(),
        )
        .unwrap();
        let mut broken = sample_replay();
        broken["map"] = serde_json::json!("");
        fs::write(
            dir.join("empty_map.json"),
            serde_json::to_string(&broken).unwrap(),
        )
        .unwrap();
        let mut broken = sample_replay();
        broken["players"] = serde_json::json!([]);
        fs::write(
            dir.join("no_players.json"),
            serde_json::to_string(&broken).unwrap(),
        )
        .unwrap();
        assert!(
            scan_dir(&dir).unwrap().is_empty(),
            "坏回放不应标成可载入，避免启动取第一条就失败"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ticks_overflow_do_not_wrap_to_zero() {
        let dir = temp_dir("overflow");
        let mut replay = sample_replay();
        replay["frames"] = serde_json::json!([{"tick": 4294967296_u64, "players": []}]);
        let file = dir.join("wide.json");
        fs::write(&file, serde_json::to_string(&replay).unwrap()).unwrap();
        let entry = summarize(&file).expect("仍是合法回放");
        assert_eq!(entry.ticks, None, "u64 超过 u32 上限时不应回绕成 0");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_replay_rejects_non_replay_json_and_mentions_filename_without_absolute_path() {
        let dir = temp_dir("read");
        let plain = dir.join("plain.json");
        fs::write(&plain, br#"{"a":1}"#).unwrap();
        let error = read_replay(&plain).unwrap_err();
        assert!(error.contains("plain.json"), "错误串要带文件名：{error}");
        assert!(!error.contains(&dir.to_string_lossy().to_string()));
        assert!(
            read_replay(&dir.join("missing.json")).is_err(),
            "缺文件应报错"
        );

        let good = dir.join("replay.json");
        fs::write(&good, serde_json::to_string(&sample_replay()).unwrap()).unwrap();
        let value = read_replay(&good).unwrap();
        assert_eq!(value["map"], "de_mirage");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_replay_enforces_size_limit() {
        let dir = temp_dir("size");
        let file = dir.join("huge.json");
        let data = vec![b' '; (MAX_REPLAY_BYTES + 1) as usize];
        fs::write(&file, data).unwrap();
        let error = read_replay(&file).unwrap_err();
        assert!(error.contains("上限"), "{error}");
        assert!(!error.contains(&dir.to_string_lossy().to_string()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_dir_reports_missing_directory_instead_of_empty_vec() {
        let dir = temp_dir("missing").join("nonexistent");
        let error = scan_dir(&dir).unwrap_err();
        assert!(error.contains("nonexistent"), "{error}");
        assert!(!error.contains(&dir.to_string_lossy().to_string()));
    }

    #[test]
    fn allowed_roots_reject_escape_and_symlinks() {
        let root = temp_dir("allow-root");
        let outside = temp_dir("allow-outside");
        let secret = outside.join("replay.json");
        fs::write(&secret, serde_json::to_string(&sample_replay()).unwrap()).unwrap();
        let policy = AllowedRoots::new([root.clone()]);

        assert_eq!(policy.validate(&root).unwrap(), root);
        let dotdot = root.join("..").join(root.file_name().unwrap());
        assert_eq!(policy.validate(&dotdot).unwrap(), root);
        assert!(policy.validate(&secret).is_err(), "库外路径必须拒绝");

        let link = root.join("link.json");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&secret, &link).is_ok();
        #[cfg(not(windows))]
        let linked = std::os::unix::fs::symlink(&secret, &link).is_ok();
        if linked {
            assert!(policy.validate(&link).is_err(), "符号链接指向库外必须拒绝");
            assert!(
                scan_dir(&root).unwrap().is_empty(),
                "扫描时也应跳过指向库外的符号链接"
            );
        }
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn list_deduplicates_canonical_paths() {
        let dir = temp_dir("dedup");
        fs::write(
            dir.join("replay.json"),
            serde_json::to_string(&sample_replay()).unwrap(),
        )
        .unwrap();
        let policy = AllowedRoots::new([dir.clone()]);
        fs::create_dir_all(dir.join("sub")).unwrap();
        let alias_dir = dir.join("sub").join("..");
        let entries = list(Some(&alias_dir), &policy).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, dir.join("replay.json").to_str().unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn env_override_is_exclusive_and_without_compile_time_paths() {
        let dir = temp_dir("env-only");
        let dirs = default_dirs_with(Some(dir.to_str().unwrap()), Some(dir.clone()));
        assert_eq!(dirs, vec![dir.clone()], "环境变量应独占库范围");
        let dirs = default_dirs_with(Some("  "), Some(dir.clone()));
        assert!(
            !dirs
                .iter()
                .any(|entry| entry == Path::new(env!("CARGO_MANIFEST_DIR")))
                || cfg!(debug_assertions),
            "debug 才允许编译期路径"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_within_is_component_based() {
        let root = Path::new("/tmp/library");
        assert!(path_within(root, Path::new("/tmp/library/replay.json")));
        assert!(path_within(root, root));
        assert!(!path_within(root, Path::new("/tmp/library2/replay.json")));
        assert!(!path_within(root, Path::new("/tmp")));
    }
}
