//! 地图雷达标定：从本机 CS2 的 `pak01_dir.vpk` 里取 `resource/overviews/*.txt`，
//! 解析出 `pos_x / pos_y / scale / rotate`，供世界坐标换算出雷达图层坐标。

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::vpk::Vpk;

/// CS2 overview 的贴图边长（统一 1024）
const OVERVIEW_IMAGE_SIZE: u32 = 1024;
/// 已知的 overview 变体后缀；归一化时循环剥离，直到没有可剥离后缀
const VARIANT_SUFFIXES: &[&str] = &[
    "_v2", "_v3", "_v4", "_v5", "_new", "_night", "_ladder", "_old",
];

/// 一张地图的雷达标定参数
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapProfile {
    /// `de_mirage` 这类地图名
    pub map: String,
    /// 贴图名，`overviews/de_mirage`
    pub material: String,
    /// 雷达图左上角对应的世界 X
    pub pos_x: f32,
    /// 雷达图左上角对应的世界 Y
    pub pos_y: f32,
    /// 每个像素代表多少世界单位
    pub scale: f32,
    /// 贴图是否被旋转过（0 / 90 / 180 / 270，或 90° 的倍数 0 / 1 / 2 / 3）
    pub rotate: f32,
    /// 雷达图边长（CS2 overview 统一 1024）
    pub image_size: u32,
    /// 实际采用的 overview 条目路径（如 `resource/overviews/de_mirage.txt`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
}

/// 整张地图表的落盘格式
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapProfiles {
    /// 取自哪个 VPK
    pub source: String,
    pub maps: Vec<MapProfile>,
}

impl MapProfile {
    /// `rotate` 转成 90° 顺时针四分之一圈数（兼容 1/2/3 与 90/180/270 两种写法）
    fn quarter_turns(rotate: f32) -> i32 {
        if !rotate.is_finite() {
            return 0;
        }
        let steps = if rotate.abs() >= 90.0 {
            rotate / 90.0
        } else {
            rotate
        };
        steps.round() as i32
    }

    /// 世界坐标 → 雷达图像素（左上原点，按 `rotate` 旋转 90° 的倍数）
    pub fn world_to_pixel(&self, world_x: f32, world_y: f32) -> (f32, f32) {
        let px = (world_x - self.pos_x) / self.scale;
        let py = (self.pos_y - world_y) / self.scale;
        let size = self.image_size as f32;
        match Self::quarter_turns(self.rotate).rem_euclid(4) {
            0 => (px, py),
            1 => (size - py, px),        // 贴图顺时针旋转 90°
            2 => (size - px, size - py), // 180°
            _ => (py, size - px),        // 贴图顺时针旋转 270°（逆时针 90°）
        }
    }

    /// 世界坐标 → 0..1 归一化坐标（左下原点，直接喂前端契约）
    pub fn world_to_norm(&self, world_x: f32, world_y: f32) -> (f32, f32) {
        let (px, py) = self.world_to_pixel(world_x, world_y);
        let size = self.image_size as f32;
        (px / size, 1.0 - py / size)
    }
}

/// 极简 KeyValues 解析：只要「键 + 标量值」，忽略注释与嵌套块
fn parse_scalars(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    let mut depth: usize = 0;
    let mut pending_key: Option<String> = None;

    while let Some(ch) = chars.next() {
        match ch {
            '/' if matches!(chars.peek(), Some('/')) => {
                // 行注释
                for next in chars.by_ref() {
                    if next == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut value = String::new();
                let mut closed = false;
                for next in chars.by_ref() {
                    if next == '"' {
                        closed = true;
                        break;
                    }
                    value.push(next);
                }
                if !closed {
                    break;
                }
                match pending_key.take() {
                    None => pending_key = Some(value),
                    Some(key) => {
                        if depth <= 1 {
                            out.push((key.to_ascii_lowercase(), value));
                        }
                    }
                }
            }
            '{' => {
                depth += 1;
                pending_key = None;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                pending_key = None;
            }
            _ => {}
        }
    }
    out
}

fn scalar<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// 把 overview 里的贴图名归一成引擎地图名：
/// `de_dust2_v2_night` / `de_mirage_night_v2` 等多重变体后缀都要对回 `de_dust2` / `de_mirage`
fn canonical_map_name(raw: &str) -> String {
    let mut name = raw.trim().trim_matches('"').trim().to_ascii_lowercase();
    while let Some(suffix) = VARIANT_SUFFIXES.iter().copied().find(|s| name.ends_with(s)) {
        let stripped = &name[..name.len() - suffix.len()];
        if stripped.is_empty() {
            break;
        }
        name = stripped.to_string();
    }
    name
}

/// overview 变体优先级：数字越小越优先（基础版 > `_v2` 等版本 > `_night` > 其它）
fn variant_priority(entry_name: &str) -> u8 {
    let mut name = entry_name.trim().trim_matches('"').to_ascii_lowercase();
    let mut priority = 0u8;
    while let Some(suffix) = VARIANT_SUFFIXES.iter().copied().find(|s| name.ends_with(s)) {
        let rank = match suffix {
            "_v2" | "_v3" | "_v4" | "_v5" => 1,
            "_night" => 2,
            _ => 3,
        };
        priority = priority.max(rank);
        name.truncate(name.len() - suffix.len());
        if name.is_empty() {
            break;
        }
    }
    priority
}

/// 校验 image_size：必须大于 0 且能被 u16 无损表示（投影函数按 16 位边长假设）
fn validate_image_size(size: u32) -> Result<u32> {
    anyhow::ensure!(size > 0, "overview image_size 必须大于 0");
    u16::try_from(size)
        .with_context(|| format!("overview image_size {size} 超出 u16 无损表示范围"))?;
    Ok(size)
}

/// 解析一份 overview 文本（VPK 里就是 CS:GO 那一套 KeyValues）
pub fn parse_overview(text: &str, fallback_map: &str) -> Result<MapProfile> {
    let pairs = parse_scalars(text);
    // 首行可能是 `// HLTV overview description file for de_dust2_v2.bsp` 这种注释，不能当地图名
    let first_line = text.lines().find(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with("//")
    });
    let raw_name = first_line
        .map(|line| line.trim().trim_matches('"'))
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback_map);
    let map = canonical_map_name(raw_name);

    let number = |key: &str| -> Result<f32> {
        scalar(&pairs, key)
            .with_context(|| format!("overview 缺少字段 {key}"))?
            .trim()
            .parse::<f32>()
            .with_context(|| format!("overview 字段 {key} 不是数字"))
    };
    let pos_x = number("pos_x")?;
    let pos_y = number("pos_y")?;
    let scale = number("scale")?;
    let rotate = scalar(&pairs, "rotate")
        .and_then(|value| value.trim().parse::<f32>().ok())
        .unwrap_or(0.0);

    anyhow::ensure!(
        pos_x.is_finite() && pos_y.is_finite(),
        "overview 的 pos_x / pos_y 必须是有限数"
    );
    anyhow::ensure!(
        scale.is_finite() && scale > 0.0,
        "overview 的 scale 必须是正有限数：{scale}"
    );
    anyhow::ensure!(
        rotate.is_finite(),
        "overview 的 rotate 必须是有限数：{rotate}"
    );

    Ok(MapProfile {
        material: scalar(&pairs, "material").unwrap_or_default().to_string(),
        map,
        pos_x,
        pos_y,
        scale,
        rotate,
        image_size: validate_image_size(OVERVIEW_IMAGE_SIZE)?,
        overview: None,
    })
}

/// 从 VPK 抽出全部 overview；同图多版本按优先级合并，并记录实际采用的条目路径
pub fn extract_from_vpk(vpk_path: &Path) -> Result<MapProfiles> {
    let vpk = Vpk::open(vpk_path)?;
    let mut candidates: Vec<(u8, String, MapProfile)> = Vec::new();
    for entry in vpk.find("resource/overviews", "txt") {
        let bytes = vpk
            .read(entry)
            .with_context(|| format!("读取 {} 失败", entry.full_name()))?;
        let text = String::from_utf8_lossy(&bytes);
        match parse_overview(&text, &entry.name) {
            Ok(mut profile) => {
                profile.overview = Some(entry.full_name());
                candidates.push((variant_priority(&entry.name), entry.full_name(), profile));
            }
            Err(error) => eprintln!("跳过 {}：{error}", entry.full_name()),
        }
    }
    anyhow::ensure!(
        !candidates.is_empty(),
        "VPK 里没有找到 resource/overviews/*.txt"
    );
    // 地图名 → 变体优先级 → 路径，保证结果可复现；同一张图只保留优先级最高的一份
    candidates.sort_by(|a, b| {
        a.2.map
            .cmp(&b.2.map)
            .then(a.0.cmp(&b.0))
            .then(a.1.cmp(&b.1))
    });
    let mut maps: Vec<MapProfile> = Vec::new();
    for (_, _, profile) in candidates {
        if maps.last().is_some_and(|last| last.map == profile.map) {
            continue;
        }
        maps.push(profile);
    }
    Ok(MapProfiles {
        source: vpk_path.display().to_string(),
        maps,
    })
}

/// 定位本机 CS2 的 `game/csgo` 目录：参数优先，其次环境变量，最后读 Steam 配置
pub fn discover_cs2(explicit: Option<&Path>) -> Result<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = explicit {
        candidates.push(path.to_path_buf());
    }
    if let Ok(dir) = std::env::var("CS2_DIR")
        && !dir.trim().is_empty()
    {
        candidates.push(PathBuf::from(dir));
    }
    candidates.extend(steam_candidates());

    for candidate in &candidates {
        if let Some(found) = normalize_cs2_dir(candidate) {
            return Ok(found);
        }
    }
    anyhow::bail!(
        "找不到 CS2 的 game/csgo 目录；用 --cs2 <路径> 或环境变量 CS2_DIR 指定。试过 {} 个候选",
        candidates.len()
    )
}

fn normalize_cs2_dir(path: &Path) -> Option<PathBuf> {
    // 接受三种写法：game/csgo、Counter-Strike Global Offensive、其 game 目录
    let direct = path.join("pak01_dir.vpk");
    if direct.is_file() {
        return Some(path.to_path_buf());
    }
    let nested = path.join("game").join("csgo").join("pak01_dir.vpk");
    if nested.is_file() {
        return Some(path.join("game").join("csgo"));
    }
    let inner = path.join("csgo").join("pak01_dir.vpk");
    if inner.is_file() {
        return Some(path.join("csgo"));
    }
    None
}

#[cfg(windows)]
fn steam_candidates() -> Vec<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let mut out = Vec::new();
    let steam_path = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Valve\\Steam")
        .ok()
        .and_then(|key| key.get_value::<String, _>("SteamPath").ok());
    let Some(steam_path) = steam_path else {
        return out;
    };
    let steam_root = PathBuf::from(steam_path);
    out.push(cs2_common_dir(&steam_root));

    // libraryfolders.vdf 里可能还有别的盘
    let folders = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(&folders) {
        for line in text.lines() {
            let line = line.trim();
            if !line.starts_with("\"path\"") {
                continue;
            }
            let value = line.rsplit('"').nth(1).unwrap_or("").replace("\\\\", "\\");
            if value.is_empty() {
                continue;
            }
            out.push(cs2_common_dir(&PathBuf::from(value)));
        }
    }
    out
}

#[cfg(not(windows))]
fn steam_candidates() -> Vec<PathBuf> {
    Vec::new()
}

fn cs2_common_dir(library_root: &Path) -> PathBuf {
    library_root
        .join("steamapps")
        .join("common")
        .join("Counter-Strike Global Offensive")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    const MIRAGE: &str = r#""de_mirage"
{
	"material"	"overviews/de_mirage"	// texture file
	"pos_x"		"-3230"	// X coordinate,
	"pos_y"		"1713"	// Y coordinate,
	"scale"		"5.00" 	// and used scale
	"rotate"	"0"	// map was rotated
	"zoom"		"0"	// optimal zoom
}
"#;

    /// 生成带多份内嵌 overview 的 VPK v1，用于验证多版本合并
    fn write_overview_vpk(path: &Path, items: &[(&str, &str)]) {
        let mut tree = Vec::new();
        tree.extend_from_slice(b"txt\0");
        tree.extend_from_slice(b"resource/overviews\0");
        let mut entry_ends = Vec::new();
        for (name, _) in items {
            tree.extend_from_slice(name.as_bytes());
            tree.push(0);
            tree.extend_from_slice(&0u32.to_le_bytes()); // CRC
            tree.extend_from_slice(&0u16.to_le_bytes()); // preload
            tree.extend_from_slice(&0x7FFFu16.to_le_bytes()); // DIR_ARCHIVE
            tree.extend_from_slice(&0u32.to_le_bytes()); // offset 占位
            tree.extend_from_slice(&0u32.to_le_bytes()); // length 占位
            tree.extend_from_slice(&0xFFFFu16.to_le_bytes());
            entry_ends.push(tree.len());
        }
        tree.push(0); // 文件名结束
        tree.push(0); // 目录结束
        tree.push(0); // 扩展名结束

        let mut file = File::create(path).unwrap();
        file.write_all(&0x55aa_1234u32.to_le_bytes()).unwrap();
        file.write_all(&1u32.to_le_bytes()).unwrap();
        file.write_all(&(tree.len() as u32).to_le_bytes()).unwrap();

        let mut cursor = 0u32;
        for (end, (_, text)) in entry_ends.iter().zip(items.iter()) {
            tree[end - 10..end - 6].copy_from_slice(&cursor.to_le_bytes());
            tree[end - 6..end - 2].copy_from_slice(&(text.len() as u32).to_le_bytes());
            cursor += text.len() as u32;
        }
        file.write_all(&tree).unwrap();
        for (_, text) in items {
            file.write_all(text.as_bytes()).unwrap();
        }
    }

    fn overview_text(name: &str, pos_x: &str, rotate: &str) -> String {
        format!(
            "\"{name}\"\n{{\n\t\"material\"\t\"overviews/{name}\"\n\t\"pos_x\"\t\"{pos_x}\"\n\t\"pos_y\"\t\"100\"\n\t\"scale\"\t\"5\"\n\t\"rotate\"\t\"{rotate}\"\n}}\n"
        )
    }

    #[test]
    fn parses_mirage_overview() {
        let profile = parse_overview(MIRAGE, "fallback").unwrap();
        assert_eq!(profile.map, "de_mirage");
        assert_eq!(profile.material, "overviews/de_mirage");
        assert_eq!(profile.pos_x, -3230.0);
        assert_eq!(profile.pos_y, 1713.0);
        assert_eq!(profile.scale, 5.0);
        assert_eq!(profile.rotate, 0.0);
        assert_eq!(profile.image_size, 1024);
        assert_eq!(profile.overview, None);
    }

    #[test]
    fn skips_comment_first_line_for_map_name() {
        let text = r#"
// HLTV overview description file for de_dust2_v2.bsp
"de_dust2_v2"
{
	"material"	"overviews/de_dust2_v2"
	"pos_x"		"-2476"
	"pos_y"		"3239"
	"scale"		"4.4"
	"rotate"	"1"
}
"#;
        let profile = parse_overview(text, "de_dust2_v2").unwrap();
        assert_eq!(profile.map, "de_dust2", "注释不能被当地图名，_v2 也要归一");
    }

    #[test]
    fn canonical_name_strips_repeated_variant_suffixes() {
        assert_eq!(canonical_map_name("de_dust2_v2_night"), "de_dust2");
        assert_eq!(canonical_map_name("de_mirage_night_v2"), "de_mirage");
        assert_eq!(canonical_map_name("de_cache_new_ladder_old"), "de_cache");
        assert_eq!(canonical_map_name("de_inferno_v3_night"), "de_inferno");
        assert_eq!(canonical_map_name("de_mirage"), "de_mirage");
    }

    #[test]
    fn maps_world_to_radar() {
        let profile = parse_overview(MIRAGE, "de_mirage").unwrap();
        // 雷达左上角那一点，像素应当接近 (0, 0)
        let (px, py) = profile.world_to_pixel(profile.pos_x, profile.pos_y);
        assert!(px.abs() < 0.001 && py.abs() < 0.001);
        // 归一化后落在左下原点：x≈0、y≈1
        let (x, y) = profile.world_to_norm(profile.pos_x, profile.pos_y);
        assert!(x.abs() < 0.001 && (y - 1.0).abs() < 0.001);
    }

    /// 校准用例：真实 demo（tick 72 出生帧）的世界坐标必须落到雷达图上的出生点位置
    ///
    /// 参考值来自 `data/radar_info/de_mirage.txt`：TSpawn (0.87, 0.36)、CTSpawn (0.28, 0.70)，
    /// 其中 y 以图片**底部**为原点，换算成像素（以左上角为原点、1024 边长）是
    /// T ≈ (891, 655)、CT ≈ (287, 307)。容差 40 像素，够容纳出生点散布。
    #[test]
    fn coords_spawn_points_land_on_radar() {
        let profile = parse_overview(MIRAGE, "de_mirage").unwrap();
        // 世界坐标由 cell_to_world 还原后实测（tick 72）：T 侧槽位 1、CT 侧槽位 6
        let (px, py) = profile.world_to_pixel(1378.0, -1487.0);
        assert!((px - 891.0).abs() < 40.0, "T 出生点 x 像素 {px}");
        assert!((py - 655.0).abs() < 40.0, "T 出生点 y 像素 {py}");
        let (px, py) = profile.world_to_pixel(-1970.5, 294.8);
        assert!((px - 287.0).abs() < 40.0, "CT 出生点 x 像素 {px}");
        assert!((py - 307.0).abs() < 40.0, "CT 出生点 y 像素 {py}");
    }

    #[test]
    fn rotate_participates_in_projection() {
        let mut profile = parse_overview(MIRAGE, "de_mirage").unwrap();
        let size = profile.image_size as f32;

        for (rotate, expected_pixel, expected_norm) in [
            (0.0, (0.0, 0.0), (0.0, 1.0)),
            (1.0, (size, 0.0), (1.0, 1.0)),
            (2.0, (size, size), (1.0, 0.0)),
            (3.0, (0.0, size), (0.0, 0.0)),
            (90.0, (size, 0.0), (1.0, 1.0)),
            (-1.0, (0.0, size), (0.0, 0.0)),
        ] {
            profile.rotate = rotate;
            let (px, py) = profile.world_to_pixel(profile.pos_x, profile.pos_y);
            assert!(
                (px - expected_pixel.0).abs() < 0.001 && (py - expected_pixel.1).abs() < 0.001,
                "rotate={rotate} 角点像素应为 {expected_pixel:?}，实际 ({px}, {py})"
            );
            let (nx, ny) = profile.world_to_norm(profile.pos_x, profile.pos_y);
            assert!(
                (nx - expected_norm.0).abs() < 0.001 && (ny - expected_norm.1).abs() < 0.001,
                "rotate={rotate} 角点归一化应为 {expected_norm:?}，实际 ({nx}, {ny})"
            );
        }

        // 非对称点：未旋转像素 (256, 128)，顺时针 90° 后应为 (1024 - 128, 256)
        profile.rotate = 1.0;
        let (px, py) = profile.world_to_pixel(
            profile.pos_x + 256.0 * profile.scale,
            profile.pos_y - 128.0 * profile.scale,
        );
        assert!((px - 896.0).abs() < 0.01 && (py - 256.0).abs() < 0.01);
    }

    #[test]
    fn parse_overview_rejects_invalid_numbers() {
        for bad in [
            "\"de_x\"\n{ \"pos_x\" \"nan\" \"pos_y\" \"0\" \"scale\" \"5\" }",
            "\"de_x\"\n{ \"pos_x\" \"inf\" \"pos_y\" \"0\" \"scale\" \"5\" }",
            "\"de_x\"\n{ \"pos_x\" \"0\" \"pos_y\" \"nan\" \"scale\" \"5\" }",
            "\"de_x\"\n{ \"pos_x\" \"0\" \"pos_y\" \"0\" \"scale\" \"0\" }",
            "\"de_x\"\n{ \"pos_x\" \"0\" \"pos_y\" \"0\" \"scale\" \"-5\" }",
            "\"de_x\"\n{ \"pos_x\" \"0\" \"pos_y\" \"0\" \"scale\" \"nan\" }",
            "\"de_x\"\n{ \"pos_x\" \"0\" \"pos_y\" \"0\" \"scale\" \"5\" \"rotate\" \"nan\" }",
        ] {
            assert!(
                parse_overview(bad, "de_x").is_err(),
                "应拒绝非法标定：{bad}"
            );
        }
        assert_eq!(validate_image_size(1024).unwrap(), 1024);
        assert!(validate_image_size(0).is_err());
        assert!(validate_image_size(65536).is_err());
    }

    #[test]
    fn extract_from_vpk_prefers_base_overview_and_records_path() {
        let dir = std::env::temp_dir().join(format!("tacticdeck-overview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vpk_path = dir.join("pak01_dir.vpk");
        write_overview_vpk(
            &vpk_path,
            &[
                (
                    "de_dust2_v2_night",
                    &overview_text("de_dust2_v2_night", "-1111", "1"),
                ),
                (
                    "de_dust2_night",
                    &overview_text("de_dust2_night", "-2222", "0"),
                ),
                ("de_dust2", &overview_text("de_dust2", "-100", "1")),
                ("de_dust2_v2", &overview_text("de_dust2_v2", "-3333", "1")),
                (
                    "de_mirage_night",
                    &overview_text("de_mirage_night", "-9000", "0"),
                ),
                ("de_mirage_v2", &overview_text("de_mirage_v2", "-500", "0")),
            ],
        );
        let profiles = extract_from_vpk(&vpk_path).unwrap();
        assert_eq!(profiles.maps.len(), 2);
        let dust2 = profiles.maps.iter().find(|m| m.map == "de_dust2").unwrap();
        assert_eq!(dust2.pos_x, -100.0, "基础版优先级最高，不受 VPK 顺序影响");
        assert_eq!(
            dust2.overview.as_deref(),
            Some("resource/overviews/de_dust2.txt")
        );
        let mirage = profiles.maps.iter().find(|m| m.map == "de_mirage").unwrap();
        assert_eq!(mirage.pos_x, -500.0, "_v2 应优先于 _night");
        assert_eq!(
            mirage.overview.as_deref(),
            Some("resource/overviews/de_mirage_v2.txt")
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
