use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use tauri::Manager as _;

mod library;

/// 十名选手各一路 POV；另有固定 2D 总览一个槽位，左栏合计 11 项。
pub const POV_SLOTS: u8 = 10;

/// 雷达底图缓存容量（含成功与失败结果）；单张 data URL 约 360 KiB
const RADAR_CACHE_CAPACITY: usize = 32;
/// 单张雷达 PNG 的大小上限，防止异常 VPK 解码撑爆内存
const MAX_RADAR_PNG_BYTES: usize = 4 * 1024 * 1024;
const RADAR_INVALID_MAP: &str = "地图名不合法（仅允许 de_ 开头的字母、数字与下划线，最长 64 字符）";
/// 脱敏后的统一失败文案：不回显 anyhow 链中的 Steam 安装绝对路径
const RADAR_FAILURE: &str = "取雷达底图失败：本机未找到该地图的 VPK 资源或解码失败";

#[derive(Debug, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub pov_slots: u8,
}

pub fn app_info() -> AppInfo {
    AppInfo {
        name: "CS2 TacticDeck".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        pov_slots: POV_SLOTS,
    }
}

#[tauri::command]
fn get_app_info() -> AppInfo {
    app_info()
}

/// 命令层授权目录：默认库目录 + Tauri 应用私有目录，全部 canonicalize 后作为白名单
fn command_roots(app: &tauri::AppHandle) -> Result<library::AllowedRoots, String> {
    let mut roots = library::default_dirs();
    if let Ok(dir) = app.path().app_data_dir() {
        roots.push(dir);
    }
    if let Ok(dir) = app.path().app_local_data_dir() {
        roots.push(dir);
    }
    if let Ok(dir) = app.path().app_cache_dir() {
        roots.push(dir);
    }
    if let Ok(dir) = app.path().app_config_dir() {
        roots.push(dir);
    }
    let policy = library::AllowedRoots::new(roots);
    if policy.is_empty() {
        return Err("没有可用的授权库目录".to_string());
    }
    Ok(policy)
}

/// 本机 demo 库列表；给 `dir` 就只扫白名单内那一个目录
#[tauri::command]
async fn list_replays(
    app: tauri::AppHandle,
    dir: Option<String>,
) -> Result<Vec<library::LibraryEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let roots = command_roots(&app)?;
        library::list(dir.as_deref().map(std::path::Path::new), &roots)
    })
    .await
    .map_err(|_| "库扫描任务失败".to_string())?
}

/// 读一份已导出的 replay.json；路径必须在白名单内，重 IO 放到阻塞线程池
#[tauri::command]
async fn load_replay(app: tauri::AppHandle, path: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let roots = command_roots(&app)?;
        let canonical = roots.validate(std::path::Path::new(&path))?;
        library::read_replay(&canonical)
    })
    .await
    .map_err(|_| "回放读取任务失败".to_string())?
}

/// 地图名白名单：只认 CS2 官方竞技图的 `de_` 前缀，挡住路径穿越与任意字符串
pub fn valid_radar_map(map: &str) -> bool {
    (4..=64).contains(&map.len())
        && map.starts_with("de_")
        && map[3..]
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[derive(Clone)]
enum RadarEntry {
    Ready(String),
    Missing(String),
}

struct RadarCache {
    entries: HashMap<String, RadarEntry>,
    order: VecDeque<String>,
    capacity: usize,
}

impl RadarCache {
    fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    fn get(&mut self, map: &str) -> Option<RadarEntry> {
        let entry = self.entries.get(map).cloned()?;
        if let Some(pos) = self.order.iter().position(|key| key == map)
            && let Some(key) = self.order.remove(pos)
        {
            self.order.push_back(key);
        }
        Some(entry)
    }

    fn insert(&mut self, map: String, entry: RadarEntry) {
        if self.entries.contains_key(&map) {
            self.get(&map);
            self.entries.insert(map, entry);
            return;
        }
        while self.order.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(map.clone());
        self.entries.insert(map, entry);
    }
}

fn radar_cache() -> &'static Mutex<RadarCache> {
    static CACHE: OnceLock<Mutex<RadarCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(RadarCache::new(RADAR_CACHE_CAPACITY)))
}

/// 成功与失败都写缓存；失败信息统一脱敏，不回显本机安装路径
fn cached_radar<E: std::fmt::Display, F: FnOnce(&str) -> Result<Vec<u8>, E>>(
    map: &str,
    cache: &Mutex<RadarCache>,
    loader: F,
) -> Result<String, String> {
    if !valid_radar_map(map) {
        return Err(RADAR_INVALID_MAP.to_string());
    }
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(map)
    {
        return match hit {
            RadarEntry::Ready(url) => Ok(url),
            RadarEntry::Missing(message) => Err(message),
        };
    }
    let result = match loader(map) {
        Ok(png) if png.len() <= MAX_RADAR_PNG_BYTES => {
            use base64::Engine as _;
            let url = format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            );
            RadarEntry::Ready(url)
        }
        Ok(_) => RadarEntry::Missing(RADAR_FAILURE.to_string()),
        Err(error) => {
            // 详细错误只留在本地日志，不回传 webview
            eprintln!("[radar_image] {map}: {error}");
            RadarEntry::Missing(RADAR_FAILURE.to_string())
        }
    };
    let reply = match &result {
        RadarEntry::Ready(url) => Ok(url.clone()),
        RadarEntry::Missing(message) => Err(message.clone()),
    };
    cache
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(map.to_string(), result);
    reply
}

/// 地图雷达底图：从本机 CS2 的 VPK 现取一张 PNG，回 data URL（成功/失败均有界缓存）
#[tauri::command]
async fn radar_image(map: String) -> Result<String, String> {
    if !valid_radar_map(&map) {
        return Err(RADAR_INVALID_MAP.to_string());
    }
    if let Some(hit) = radar_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&map)
    {
        return match hit {
            RadarEntry::Ready(url) => Ok(url),
            RadarEntry::Missing(message) => Err(message),
        };
    }
    tauri::async_runtime::spawn_blocking(move || {
        cached_radar(&map, radar_cache(), |name| {
            tacticdeck_map::radar::radar_png(name, None)
        })
    })
    .await
    .map_err(|_| RADAR_FAILURE.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            list_replays,
            load_replay,
            radar_image
        ])
        .run(tauri::generate_context!())
        .expect("Tauri 启动失败");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_reports_ten_player_slots() {
        let info = app_info();
        assert_eq!(info.pov_slots, POV_SLOTS);
        assert_eq!(info.pov_slots, 10);
    }

    #[test]
    fn app_info_version_matches_cargo_manifest() {
        let info = app_info();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(!info.version.is_empty());
    }

    #[test]
    fn radar_map_whitelist_rejects_paths_and_unknown_prefixes() {
        assert!(valid_radar_map("de_mirage"));
        assert!(valid_radar_map("de_dust2_2026"));
        assert!(!valid_radar_map("de_"));
        assert!(!valid_radar_map("../../etc/passwd"));
        assert!(!valid_radar_map("C:\\Steam\\steamapps\\common"));
        assert!(!valid_radar_map("cs_office"));
        assert!(!valid_radar_map(&format!("de_{}", "a".repeat(70))));
        assert!(!valid_radar_map("de_mirage/radar"));
    }

    #[test]
    fn radar_cache_negatively_caches_failures_and_sanitizes_errors() {
        let cache = Mutex::new(RadarCache::new(8));
        let mut calls = 0;
        let secret = "C:\\Program Files (x86)\\Steam\\steamapps\\common\\CSGO\\game";
        let mut loader = |_map: &str| -> Result<Vec<u8>, String> {
            calls += 1;
            Err(format!("在 {secret} 找不到 VPK"))
        };
        for _ in 0..3 {
            let error = cached_radar("de_unknown", &cache, &mut loader).unwrap_err();
            assert!(!error.contains(secret), "错误信息不得回显安装路径：{error}");
            assert!(!error.contains("VPK 查找"), "{error}");
        }
        assert_eq!(calls, 1, "失败结果必须进入负缓存，避免重复 VPK 开销");
        assert_eq!(cache.lock().unwrap().entries.len(), 1);
    }

    #[test]
    fn radar_cache_is_bounded_and_caches_success() {
        let cache = Mutex::new(RadarCache::new(2));
        let ok = cached_radar("de_mirage", &cache, |_| {
            Ok::<Vec<u8>, String>(vec![1, 2, 3])
        })
        .unwrap();
        assert!(ok.starts_with("data:image/png;base64,"));
        assert_eq!(
            cached_radar("de_mirage", &cache, |_| -> Result<Vec<u8>, String> {
                panic!("应命中缓存")
            })
            .unwrap(),
            ok
        );

        for map in ["de_inferno", "de_nuke"] {
            cached_radar(map, &cache, |_| -> Result<Vec<u8>, String> {
                Err("failure".into())
            })
            .unwrap_err();
        }
        assert_eq!(
            cache.lock().unwrap().entries.len(),
            2,
            "缓存不得超过容量上限"
        );
        assert!(cache.lock().unwrap().get("de_mirage").is_none());
    }

    #[test]
    fn radar_loader_rejects_oversized_png() {
        let cache = Mutex::new(RadarCache::new(4));
        let error = cached_radar("de_mirage", &cache, |_| {
            Ok::<Vec<u8>, String>(vec![0; MAX_RADAR_PNG_BYTES + 1])
        })
        .unwrap_err();
        assert_eq!(error, RADAR_FAILURE);
        assert!(matches!(
            cache.lock().unwrap().get("de_mirage"),
            Some(RadarEntry::Missing(_))
        ));
    }
}
