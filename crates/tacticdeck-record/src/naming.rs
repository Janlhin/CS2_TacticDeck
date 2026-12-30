//! 输出命名规则（纯函数）：同一输入恒定输出，不含时间戳、随机数或环境相关项。
//!
//! - 文件名含地图名、回合号、选手 slot；
//! - 路径非法字符（`< > : " / \ | ? *` 与控制字符）替换为下划线；
//! - 回合号补零到至少 4 位（`round0000` … `round9999`）、slot 补零到 2 位
//!   （`slot01` … `slot10`）。补零宽度一致时字典序与数值序相同，round 跨过 9 / 99 / 999
//!   也不会翻转；超过 9999 时数字位数自然增长，故命名契约限定 round ≤ 9999。
//! - [`parse_video_file_name`] / [`parse_metadata_round`] 是消费方解析入口，与生成规则同步。

/// 非法字符统一替换成这个字符
const ILLEGAL_REPLACEMENT: char = '_';
/// 回合号最小补零宽度
const ROUND_WIDTH: usize = 4;
/// slot 固定补零宽度
const SLOT_WIDTH: usize = 2;

/// 把一段组件名清洗成安全的文件名字符串；清洗结果对同一输入恒定
fn sanitize_component(raw: &str) -> String {
    let mut out: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ILLEGAL_REPLACEMENT,
            c if c.is_control() => ILLEGAL_REPLACEMENT,
            c => c,
        })
        .collect();
    // 连续下划线压成一个，避免斜杠 / 冒号串起来后留下多段下划线
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    let trimmed = out.trim_matches(ILLEGAL_REPLACEMENT).trim().to_string();
    if trimmed.is_empty() {
        "unknown".to_string()
    } else {
        trimmed
    }
}

/// 视频文件名：`<map>_round<NNNN>_slot<NN>.mp4`
#[must_use]
pub fn video_file_name(map: &str, round: u32, slot: u8) -> String {
    let map = sanitize_component(map);
    format!("{map}_round{round:0ROUND_WIDTH$}_slot{slot:0SLOT_WIDTH$}.mp4")
}

/// 回合级 tick 元数据文件名：`<map>_round<NNNN>_meta.json`
///
/// 元数据是一回合一份、内含全部轨，所以文件名不带 slot。
#[must_use]
pub fn metadata_file_name(map: &str, round: u32) -> String {
    let map = sanitize_component(map);
    format!("{map}_round{round:0ROUND_WIDTH$}_meta.json")
}

/// 从视频文件名中解析 `_slotNN` 后缀（固定两位数字，01..=10）。
/// 返回 `None` 表示缺少该后缀或格式不合法。
#[must_use]
pub(crate) fn slot_from_video_file(name: &str) -> Option<u8> {
    let stem = name.strip_suffix(".mp4").unwrap_or(name);
    let (_, digits) = stem.rsplit_once("_slot")?;
    if digits.len() != SLOT_WIDTH || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u8>().ok()
}

fn parse_round_digits(digits: &str) -> Option<u32> {
    if digits.len() < ROUND_WIDTH || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

/// 解析 [`video_file_name`] 产物：返回 `(map, round, slot)`。
/// 地图名中的 `_round` / `_slot` 按最后一次出现处切分。
#[must_use]
pub fn parse_video_file_name(name: &str) -> Option<(String, u32, u8)> {
    let stem = name.strip_suffix(".mp4")?;
    let slot = slot_from_video_file(name)?;
    let (prefix, _) = stem.rsplit_once("_slot")?;
    let (map, round_digits) = prefix.rsplit_once("_round")?;
    if map.is_empty() {
        return None;
    }
    let round = parse_round_digits(round_digits)?;
    Some((map.to_string(), round, slot))
}

/// 解析 [`metadata_file_name`] 产物：返回 `(map, round)`。
#[must_use]
pub fn parse_metadata_round(name: &str) -> Option<(String, u32)> {
    let stem = name.strip_suffix("_meta.json")?;
    let (map, round_digits) = stem.rsplit_once("_round")?;
    if map.is_empty() {
        return None;
    }
    let round = parse_round_digits(round_digits)?;
    Some((map.to_string(), round))
}

#[cfg(test)]
mod tests {
    use super::{metadata_file_name, parse_metadata_round, parse_video_file_name, video_file_name};

    #[test]
    fn same_input_produces_same_output() {
        let a = video_file_name("de_mirage", 4, 3);
        let b = video_file_name("de_mirage", 4, 3);
        assert_eq!(a, b);
        let c = metadata_file_name("de_mirage", 4);
        let d = metadata_file_name("de_mirage", 4);
        assert_eq!(c, d);
    }

    #[test]
    fn slot_zero_padding_keeps_numeric_and_lexical_order() {
        let slot1 = video_file_name("de_mirage", 4, 1);
        let slot10 = video_file_name("de_mirage", 4, 10);
        assert!(slot1 < slot10, "补零后 slot1 应排在 slot10 之前");
        assert!(slot1.contains("slot01"));
        assert!(slot10.contains("slot10"));
    }

    #[test]
    fn round_zero_padding_keeps_lexical_order_across_99_to_100() {
        let rounds = [0u32, 1, 9, 10, 99, 100, 101, 999, 1000, 9999];
        for window in rounds.windows(2) {
            let (low, high) = (window[0], window[1]);
            assert!(
                video_file_name("de_mirage", low, 1) < video_file_name("de_mirage", high, 1),
                "视频文件名 round {low} 应排在 {high} 之前"
            );
            assert!(
                metadata_file_name("de_mirage", low) < metadata_file_name("de_mirage", high),
                "元数据文件名 round {low} 应排在 {high} 之前"
            );
        }
        assert_eq!(
            video_file_name("de_mirage", 100, 1),
            "de_mirage_round0100_slot01.mp4"
        );
        assert_eq!(
            metadata_file_name("de_mirage", 100),
            "de_mirage_round0100_meta.json"
        );
    }

    #[test]
    fn consumer_parsers_roundtrip_generated_names() {
        for (round, slot) in [(0, 1), (4, 10), (99, 3), (100, 7), (9999, 10)] {
            let video = video_file_name("de_mirage", round, slot);
            assert_eq!(
                parse_video_file_name(&video),
                Some(("de_mirage".to_string(), round, slot))
            );
            let meta = metadata_file_name("de_mirage", round);
            assert_eq!(
                parse_metadata_round(&meta),
                Some(("de_mirage".to_string(), round))
            );
        }
        assert_eq!(
            parse_video_file_name("de_mirage.v2_round0100_slot02.mp4"),
            Some(("de_mirage.v2".to_string(), 100, 2))
        );
        assert_eq!(parse_video_file_name("de_mirage_round04_slot01.mp4"), None);
        assert_eq!(parse_metadata_round("de_mirage_round04_meta.json"), None);
        assert_eq!(parse_video_file_name("de_mirage_round0100_slot1.mp4"), None);
    }

    #[test]
    fn illegal_path_chars_are_replaced() {
        let name = video_file_name("de/mirage:ct?|x", 2, 8);
        for illegal in ['<', '>', ':', '"', '/', '\\', '|', '?', '*'] {
            assert!(!name.contains(illegal), "{illegal} 不该出现在文件名里");
        }
        assert!(name.ends_with(".mp4"));
    }

    #[test]
    fn empty_map_falls_back_to_unknown() {
        assert_eq!(metadata_file_name("   ", 0), "unknown_round0000_meta.json");
    }

    #[test]
    fn file_names_carry_map_round_and_slot() {
        let name = video_file_name("de_nuke", 7, 6);
        assert!(name.starts_with("de_nuke_round0007_slot06"));
        assert_eq!(
            metadata_file_name("de_nuke", 7),
            "de_nuke_round0007_meta.json"
        );
    }
}
