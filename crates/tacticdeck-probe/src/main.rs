use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use source2_demo::prelude::*;
use std::fs::File;
use std::io::BufReader;

include!("schema.rs");
include!("probe.rs");

use tacticdeck_map::map_profile::{self, MapProfile, MapProfiles};
use tacticdeck_map::radar::RgbaImage;

/// 有效帧占比低于此值时认为导出明显异常，直接报错
const MIN_VALID_FRAME_RATIO: f32 = 0.01;
/// 低于此比例时打印告警，提示帧筛选可能过严
const WARN_VALID_FRAME_RATIO: f32 = 0.5;

/// 把采到的世界坐标按「地图雷达标定」或「包围盒」压到 0..1
fn build_frames(probe: &Probe, profile: Option<&MapProfile>) -> (Vec<Frame>, [f32; 4]) {
    let bounds = probe.bounds.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let [min_x, min_y, max_x, max_y] = bounds;
    let span = (max_x - min_x).max(max_y - min_y).max(1.0);
    let center_x = (min_x + max_x) * 0.5;
    let center_y = (min_y + max_y) * 0.5;

    let frames = probe
        .raw_frames
        .iter()
        .filter_map(|(tick, rows)| {
            // 与 bounds 统计同源：只有十人齐全且世界坐标有效的行才可能成帧
            if !valid_raw_row(rows) {
                return None;
            }
            let players: Vec<PlayerFrame> = rows
                .iter()
                .map(|(slot, x, y, yaw, hp, alive)| {
                    let (nx, ny) = match profile {
                        Some(profile) => profile.world_to_norm(*x, *y),
                        // 没有标定时退化成等比例包围盒：不拉变形，但对不上雷达图
                        None => (0.5 + (x - center_x) / span, 0.5 - (y - center_y) / span),
                    };
                    PlayerFrame {
                        slot: *slot,
                        x: nx,
                        y: ny,
                        dir: *yaw,
                        hp: *hp,
                        alive: *alive,
                    }
                })
                .collect();
            // 只留「十人齐全、坐标都落在 0..1」的帧：热身与掉线帧、个别实体读歪的帧直接丢
            if !players
                .iter()
                .all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y))
            {
                return None;
            }
            Some(Frame {
                tick: *tick,
                players,
            })
        })
        .collect();
    (frames, bounds)
}

/// 拒绝 0 帧或有效率过低的导出，输出统计信息便于定位，而不是静默写空回放
fn ensure_export_usable(probe: &Probe, frames: &[Frame]) -> Result<()> {
    let raw = probe.raw_frames.len();
    let valid = frames.len();
    let ratio = if raw == 0 {
        0.0
    } else {
        valid as f32 / raw as f32
    };
    let stats = format!(
        "原始采样 {raw} 行、有效 {valid} 帧（{:.1}%）、花名册 {} 人、回合 {} 个、击杀 {} 条、地图 {}",
        ratio * 100.0,
        probe.roster.len(),
        probe.rounds.len(),
        probe.events.len(),
        probe.map
    );
    if valid == 0 {
        bail!("导出 0 帧，已拒绝写出空回放：{stats}");
    }
    if ratio < MIN_VALID_FRAME_RATIO {
        bail!(
            "有效帧占比过低（{:.1}%），已拒绝写出回放：{stats}",
            ratio * 100.0
        );
    }
    if ratio < WARN_VALID_FRAME_RATIO {
        eprintln!("警告：有效帧占比偏低（{:.1}%）：{stats}", ratio * 100.0);
    }
    Ok(())
}

/// 校验地图标定参数，挡住 scale<=0 / NaN / inf 与 imageSize 截断
fn validate_map_profiles(profiles: &MapProfiles) -> Result<()> {
    for profile in &profiles.maps {
        ensure!(
            profile.scale > 0.0 && profile.scale.is_finite(),
            "地图 {} 标定 scale 非法：{}（必须为正且有限）",
            profile.map,
            profile.scale
        );
        ensure!(
            profile.pos_x.is_finite() && profile.pos_y.is_finite() && profile.rotate.is_finite(),
            "地图 {} 标定坐标/旋转角不是有限数",
            profile.map
        );
        ensure!(
            profile.image_size > 0 && u16::try_from(profile.image_size).is_ok(),
            "地图 {} 标定 imageSize 非法：{}（必须 1..=65535，避免 u16 截断）",
            profile.map,
            profile.image_size
        );
    }
    Ok(())
}

#[derive(Debug)]
struct Cli {
    demo: Option<String>,
    out: Option<String>,
    validate: Option<String>,
    step: u32,
    extract_maps: bool,
    extract_radar: Option<String>,
    check_radar: Option<String>,
    cs2_dir: Option<String>,
    map_profile_path: Option<String>,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            demo: None,
            out: None,
            validate: None,
            step: 8,
            extract_maps: false,
            extract_radar: None,
            check_radar: None,
            cs2_dir: None,
            map_profile_path: None,
        }
    }
}

/// 读取 flag 的取值：缺值或把下一个 flag 当值消费都直接报错
fn take_value(args: &[String], i: &mut usize, flag: &str) -> Result<String> {
    *i += 1;
    let value = args
        .get(*i)
        .ok_or_else(|| anyhow::anyhow!("{flag} 缺少取值"))?;
    ensure!(!value.is_empty(), "{flag} 的取值为空");
    ensure!(
        !value.starts_with("--"),
        "{flag} 缺少取值，不能把 {value} 当成它的取值"
    );
    Ok(value.clone())
}

fn parse_args(args: &[String]) -> Result<Cli> {
    let mut cli = Cli::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => cli.demo = Some(take_value(args, &mut i, "--demo")?),
            "--out" => cli.out = Some(take_value(args, &mut i, "--out")?),
            "--validate" => cli.validate = Some(take_value(args, &mut i, "--validate")?),
            "--step" => {
                let value = take_value(args, &mut i, "--step")?;
                cli.step = value.parse::<u32>().context("--step 必须是正整数")?;
                ensure!(cli.step >= 1, "--step 必须 >= 1（0 会变成逐 tick 采样）");
            }
            "--extract-maps" => cli.extract_maps = true,
            "--extract-radar" => {
                cli.extract_radar = Some(take_value(args, &mut i, "--extract-radar")?)
            }
            "--check-radar" => cli.check_radar = Some(take_value(args, &mut i, "--check-radar")?),
            "--cs2" => cli.cs2_dir = Some(take_value(args, &mut i, "--cs2")?),
            "--map-profile" => {
                cli.map_profile_path = Some(take_value(args, &mut i, "--map-profile")?)
            }
            other => bail!("未知参数 {other}"),
        }
        i += 1;
    }
    Ok(cli)
}

fn main() -> Result<()> {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(run)
        .context("起解析线程失败")?;
    handle
        .join()
        .map_err(|_| anyhow::anyhow!("解析线程崩了"))??;
    Ok(())
}

// 解析上下文含 8192 个实体槽，debug 下帧本身就有几百 KB，必须在 64 MiB 栈线程里跑
#[allow(unknown_lints, clippy::large_unopt_stack_frames)]
fn run() -> Result<()> {
    let cli = parse_args(&std::env::args().skip(1).collect::<Vec<_>>())?;

    if let Some(path) = cli.validate {
        return validate_replay(&path);
    }

    if cli.extract_maps {
        let cs2 = map_profile::discover_cs2(cli.cs2_dir.as_deref().map(std::path::Path::new))?;
        let vpk_path = cs2.join("pak01_dir.vpk");
        println!("CS2 目录：{}", cs2.display());
        let profiles = map_profile::extract_from_vpk(&vpk_path)?;
        validate_map_profiles(&profiles)?;
        let out = cli.out.unwrap_or_else(|| "map-profile.json".to_string());
        let json = serde_json::to_string(&profiles).context("序列化 map-profile.json 失败")?;
        std::fs::write(&out, json).with_context(|| format!("写 {out} 失败"))?;
        println!(
            "地图 {} 张 → {out}（来源 {}）",
            profiles.maps.len(),
            profiles.source
        );
        if let Some(mirage) = profiles.maps.iter().find(|map| map.map == "de_mirage") {
            println!(
                "de_mirage: pos_x={} pos_y={} scale={} rotate={}",
                mirage.pos_x, mirage.pos_y, mirage.scale, mirage.rotate
            );
        }
        return Ok(());
    }

    if let Some(map) = cli.extract_radar {
        let out = cli.out.unwrap_or_else(|| format!("{map}_radar.png"));
        let png = tacticdeck_map::radar::radar_png(
            &map,
            cli.cs2_dir.as_deref().map(std::path::Path::new),
        )?;
        std::fs::write(&out, &png).with_context(|| format!("写 {out} 失败"))?;
        println!("{map} 雷达底图 → {out}（{} 字节）", png.len());
        return Ok(());
    }

    if let Some(path) = cli.check_radar {
        let cs2 = cli.cs2_dir.as_deref().map(std::path::Path::new);
        return check_radar_cover(&path, cs2);
    }

    let demo = cli
        .demo
        .context("缺少 --demo <file.dem> 或 --extract-maps")?;
    let out = cli.out.context("缺少 --out <replay.json>")?;

    let file = File::open(&demo).with_context(|| format!("打开 {demo} 失败"))?;
    let mut parser = Parser::from_reader(BufReader::new(file))?;
    let probe = parser.add_observer(Probe {
        step: cli.step,
        ..Probe::default()
    });
    parser.run_to_end()?;

    let probe = probe.borrow_mut();
    if probe.roster.is_empty() {
        anyhow::bail!("没有识别到任何选手：demo 可能不是 CS2 比赛录像");
    }
    let map_name = if probe.map.is_empty() {
        "unknown".to_string()
    } else {
        probe.map.clone()
    };
    let profiles = match cli.map_profile_path.as_deref() {
        Some(path) => {
            let profiles = serde_json::from_str::<MapProfiles>(
                &std::fs::read_to_string(path).with_context(|| format!("读 {path} 失败"))?,
            )
            .with_context(|| format!("解析 {path} 失败"))?;
            validate_map_profiles(&profiles)?;
            Some(profiles)
        }
        None => None,
    };
    let profile = profiles
        .as_ref()
        .and_then(|all| all.maps.iter().find(|item| item.map == map_name));
    if profiles.is_some() && profile.is_none() {
        eprintln!("地图 {map_name} 没有标定参数，退回包围盒归一化");
    }
    if profile.is_some() {
        eprintln!("坐标换算走雷达标定（pos_x / pos_y / scale）");
    }
    let (frames, bounds) = build_frames(&probe, profile);
    ensure_export_usable(&probe, &frames)?;
    let replay = Replay {
        map: map_name.clone(),
        tick_rate: probe.tick_rate,
        players: probe
            .roster
            .iter()
            .map(|r| PlayerMeta {
                slot: r.slot,
                name: r.name.clone(),
                team: r.team.clone(),
            })
            .collect(),
        rounds: probe
            .rounds
            .iter()
            .enumerate()
            .map(|(index, r)| RoundInfo {
                index: index as u32,
                start_tick: r.start_tick,
                end_tick: r.end_tick,
                winner: r.winner.clone(),
            })
            .collect(),
        frames,
        events: {
            let mut events = probe.events.clone();
            events.sort_by_key(|e| e.tick);
            events
        },
        meta: ReplayMeta {
            source: demo.clone(),
            tick_step: probe.step,
            normalize: if profile.is_some() {
                "radar".to_string()
            } else {
                "bbox-uniform".to_string()
            },
            bounds,
            controllers: probe.roster.len() as u32,
            unmapped_kills: probe.unmapped_kills,
            world_kills: probe.world_kills,
        },
    };

    validate_replay_data(&replay)?;
    let json = serde_json::to_string(&replay).context("序列化 replay.json 失败")?;
    std::fs::write(&out, json).with_context(|| format!("写 {out} 失败"))?;
    println!(
        "回合 {} 个，帧 {} 条，击杀 {} 条（未映射 {}），选手 {} 人，地图 {}",
        replay.rounds.len(),
        replay.frames.len(),
        replay.events.len(),
        replay.meta.unmapped_kills,
        replay.players.len(),
        replay.map
    );
    Ok(())
}

/// 校验 replay.json 的全部契约规则（与 `docs/replay-json-fields.md` / `tests/replay-contract.test.ts` 对齐）
fn validate_replay_data(replay: &Replay) -> Result<()> {
    ensure!(!replay.map.is_empty(), "map 为空");
    ensure!(
        replay.tick_rate > 0.0 && replay.tick_rate.is_finite(),
        "tickRate 必须为正且有限"
    );
    ensure!(
        replay.players.len() == 10,
        "选手必须 10 人，实际 {}",
        replay.players.len()
    );
    let mut roster_slots = BTreeSet::new();
    for (index, player) in replay.players.iter().enumerate() {
        ensure!(
            player.slot == index as u8 + 1,
            "槽位应连续 1..10，第 {index} 项是 {}",
            player.slot
        );
        ensure!(!player.name.is_empty(), "选手 {} 名字为空", player.slot);
        ensure!(
            player.team == "t" || player.team == "ct",
            "选手 {} 阵营非法",
            player.slot
        );
        roster_slots.insert(player.slot);
    }
    ensure!(roster_slots.len() == 10, "花名册槽位不唯一");
    ensure!(
        replay.meta.tick_step >= 1,
        "meta.tickStep 必须 >= 1，实际 {}",
        replay.meta.tick_step
    );

    ensure!(!replay.rounds.is_empty(), "没有回合");
    for (index, round) in replay.rounds.iter().enumerate() {
        ensure!(
            round.index == index as u32,
            "回合 index 应从 0 连续递增，第 {index} 项是 {}",
            round.index
        );
        ensure!(
            round.start_tick <= round.end_tick,
            "回合 {} 起止 tick 反了",
            round.index
        );
        ensure!(
            round
                .winner
                .as_deref()
                .is_none_or(|winner| winner == "t" || winner == "ct"),
            "回合 {} winner 非法：{:?}",
            round.index,
            round.winner
        );
        if let Some(prev) = index.checked_sub(1).map(|i| &replay.rounds[i]) {
            ensure!(
                round.start_tick >= prev.start_tick,
                "回合 {} 起点早于上一回合 {}",
                round.index,
                prev.index
            );
            ensure!(
                round.start_tick >= prev.end_tick,
                "回合 {} 与上一回合 {} 重叠（仅允许共享边界）",
                round.index,
                prev.index
            );
        }
    }

    ensure!(!replay.frames.is_empty(), "没有帧");
    let mut last_tick: Option<u32> = None;
    for frame in &replay.frames {
        if let Some(last) = last_tick {
            ensure!(
                frame.tick > last,
                "帧 tick 必须严格递增，{} 出现在 {} 之后",
                frame.tick,
                last
            );
        }
        last_tick = Some(frame.tick);
        ensure!(
            frame.players.len() == 10,
            "tick {} 只有 {} 名选手",
            frame.tick,
            frame.players.len()
        );
        let mut frame_slots = BTreeSet::new();
        for player in &frame.players {
            ensure!(
                roster_slots.contains(&player.slot),
                "tick {} 槽位 {} 不在花名册 1..10 内",
                frame.tick,
                player.slot
            );
            ensure!(
                frame_slots.insert(player.slot),
                "tick {} 槽位 {} 重复",
                frame.tick,
                player.slot
            );
            ensure!(
                (0.0..=1.0).contains(&player.x) && (0.0..=1.0).contains(&player.y),
                "tick {} 槽位 {} 坐标越界 ({}, {})",
                frame.tick,
                player.slot,
                player.x,
                player.y
            );
        }
        ensure!(
            frame_slots.len() == 10,
            "tick {} 帧内槽位集合与花名册 1..10 不一致",
            frame.tick
        );
    }

    let mut last_event_tick: Option<u32> = None;
    for event in &replay.events {
        ensure!(
            (1..=10).contains(&event.killer) && (1..=10).contains(&event.victim),
            "击杀事件槽位越界"
        );
        ensure!(
            event.killer != event.victim,
            "击杀事件 killer 与 victim 不能同为槽位 {}",
            event.killer
        );
        if let Some(last) = last_event_tick {
            ensure!(
                event.tick >= last,
                "击杀事件 tick 必须非递减，{} 出现在 {} 之后",
                event.tick,
                last
            );
        }
        last_event_tick = Some(event.tick);
        ensure!(
            replay
                .rounds
                .iter()
                .any(|round| round.start_tick <= event.tick && event.tick <= round.end_tick),
            "击杀事件 tick {} 不在任何回合范围内",
            event.tick
        );
    }
    println!(
        "校验通过：{} 个回合、{} 条帧、{} 条击杀、{} 名选手",
        replay.rounds.len(),
        replay.frames.len(),
        replay.events.len(),
        replay.players.len()
    );
    Ok(())
}

fn validate_replay(path: &str) -> Result<()> {
    let raw = std::fs::read_to_string(path).with_context(|| format!("读 {path} 失败"))?;
    let replay: Replay = serde_json::from_str(&raw).context("replay.json 结构不合法")?;
    validate_replay_data(&replay)
}

/// 把回放里每个点位投到雷达图上，算「落在不透明像素上的比例」
fn check_radar_cover(path: &str, cs2_dir: Option<&std::path::Path>) -> Result<()> {
    let raw = std::fs::read_to_string(path).with_context(|| format!("读 {path} 失败"))?;
    let replay: Replay = serde_json::from_str(&raw).context("replay.json 结构不合法")?;
    let image = tacticdeck_map::radar::radar_rgba(&replay.map, cs2_dir)?;
    let rate = radar_cover_rate(&image, &replay.frames)?;
    println!(
        "{}：{} 帧、{} 个落点，命中率 {:.1}%",
        replay.map,
        replay.frames.len(),
        replay.frames.len() * 10,
        rate
    );
    Ok(())
}

fn radar_cover_rate(image: &RgbaImage, frames: &[Frame]) -> Result<f32> {
    ensure!(
        image.width > 0 && image.height > 0,
        "雷达底图尺寸非法：{}x{}",
        image.width,
        image.height
    );
    let width = image.width as usize;
    let height = image.height as usize;
    let expected = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .context("雷达底图尺寸溢出")?;
    ensure!(
        image.rgba.len() == expected,
        "雷达底图像素长度与宽高不匹配：{} vs {expected}",
        image.rgba.len()
    );
    let max_x = width.saturating_sub(1);
    let max_y = height.saturating_sub(1);
    let solid = |x: usize, y: usize| {
        image
            .rgba
            .get((y * width + x) * 4 + 3)
            .copied()
            .unwrap_or(0)
            > 0
    };

    let mut inside = 0usize;
    let mut total = 0usize;
    let mut outside = Vec::new();
    for frame in frames {
        for player in &frame.players {
            // 归一化坐标按「像素中心」落到 0..width-1，边界上的 1.0 就是最后一列，不算 miss
            let px = (player.x.clamp(0.0, 1.0) * max_x as f32)
                .round()
                .clamp(0.0, max_x as f32) as usize;
            let py = ((1.0 - player.y.clamp(0.0, 1.0)) * max_y as f32)
                .round()
                .clamp(0.0, max_y as f32) as usize;
            total += 1;
            let hit = solid(px, py);
            if hit {
                inside += 1;
            } else if outside.len() < 5 {
                outside.push((frame.tick, player.slot, player.x, player.y));
            }
        }
    }
    ensure!(total > 0, "回放里没有点位，无法核算雷达命中率");
    let rate = inside as f32 / total as f32 * 100.0;
    if !outside.is_empty() {
        println!("抽样越界：{outside:?}");
    }
    ensure!(
        rate >= 98.0,
        "命中率 {rate:.1}% 低于门槛 98%，坐标口径可能不对"
    );
    Ok(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_replay() -> Replay {
        let players = (1..=10)
            .map(|slot| PlayerMeta {
                slot,
                name: format!("P{slot}"),
                team: if slot <= 5 { "t" } else { "ct" }.to_string(),
            })
            .collect();
        let frame = |tick: u32| Frame {
            tick,
            players: (1..=10)
                .map(|slot| PlayerFrame {
                    slot,
                    x: 0.5,
                    y: 0.5,
                    dir: 0.0,
                    hp: 100,
                    alive: true,
                })
                .collect(),
        };
        Replay {
            map: "de_mirage".to_string(),
            tick_rate: 64.0,
            players,
            rounds: vec![
                RoundInfo {
                    index: 0,
                    start_tick: 65,
                    end_tick: 5735,
                    winner: None,
                },
                RoundInfo {
                    index: 1,
                    start_tick: 5735,
                    end_tick: 12000,
                    winner: Some("ct".to_string()),
                },
            ],
            frames: vec![frame(72), frame(80), frame(6000)],
            events: vec![
                KillEvent {
                    tick: 2475,
                    killer: 1,
                    victim: 6,
                    headshot: true,
                },
                KillEvent {
                    tick: 6000,
                    killer: 7,
                    victim: 2,
                    headshot: false,
                },
            ],
            meta: ReplayMeta {
                source: "sample.dem".to_string(),
                tick_step: 8,
                normalize: "bbox-uniform".to_string(),
                bounds: [0.0, 0.0, 1.0, 1.0],
                controllers: 10,
                unmapped_kills: 0,
                world_kills: 0,
            },
        }
    }

    #[test]
    fn validate_accepts_well_formed_replay() {
        let replay = sample_replay();
        assert!(validate_replay_data(&replay).is_ok());
    }

    #[test]
    fn validate_rejects_duplicate_frame_tick() {
        let mut replay = sample_replay();
        replay.frames[1].tick = replay.frames[0].tick;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("严格递增"), "{err}");
    }

    #[test]
    fn validate_rejects_duplicate_slots_in_frame() {
        let mut replay = sample_replay();
        for player in &mut replay.frames[0].players {
            player.slot = 1;
        }
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("重复"), "{err}");
    }

    #[test]
    fn validate_rejects_slot_outside_roster() {
        let mut replay = sample_replay();
        replay.frames[0].players[0].slot = 11;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("不在花名册"), "{err}");
    }

    #[test]
    fn validate_rejects_non_finite_coordinates() {
        let mut replay = sample_replay();
        replay.frames[0].players[0].x = f32::NAN;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("坐标越界"), "{err}");
    }

    #[test]
    fn validate_rejects_out_of_order_rounds() {
        let mut replay = sample_replay();
        replay.rounds[1].start_tick = 100;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("重叠"), "{err}");
    }

    #[test]
    fn validate_rejects_non_contiguous_round_index() {
        let mut replay = sample_replay();
        replay.rounds[1].index = 7;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("回合 index"), "{err}");
    }

    #[test]
    fn validate_rejects_invalid_winner() {
        let mut replay = sample_replay();
        replay.rounds[1].winner = Some("spectator".to_string());
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("winner"), "{err}");
    }

    #[test]
    fn validate_rejects_self_kill() {
        let mut replay = sample_replay();
        replay.events[0].victim = replay.events[0].killer;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("不能同为槽位"), "{err}");
    }

    #[test]
    fn validate_rejects_event_outside_rounds() {
        let mut replay = sample_replay();
        replay.events[0].tick = 10;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("不在任何回合范围内"), "{err}");
    }

    #[test]
    fn validate_rejects_unsorted_events() {
        let mut replay = sample_replay();
        replay.events[1].tick = 100;
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("非递减"), "{err}");
    }

    #[test]
    fn validate_rejects_zero_frames() {
        let mut replay = sample_replay();
        replay.frames.clear();
        let err = validate_replay_data(&replay).unwrap_err().to_string();
        assert!(err.contains("没有帧"), "{err}");
    }

    #[test]
    fn cli_rejects_missing_or_flag_like_values() {
        let cases: &[&[&str]] = &[
            &["--extract-radar", "--out", "x.png"],
            &["--demo"],
            &["--step", "--out", "x.json"],
            &["--map-profile", "--validate", "x.json"],
            &["--cs2"],
        ];
        for case in cases {
            let args: Vec<String> = case.iter().map(|s| s.to_string()).collect();
            let err = parse_args(&args).unwrap_err().to_string();
            assert!(err.contains("缺少取值"), "case {case:?}: {err}");
        }
    }

    #[test]
    fn cli_rejects_step_zero_and_accepts_positive_step() {
        let args = vec!["--step".to_string(), "0".to_string()];
        let err = parse_args(&args).unwrap_err().to_string();
        assert!(err.contains(">= 1"), "{err}");
        let args = vec!["--step".to_string(), "1".to_string()];
        assert_eq!(parse_args(&args).unwrap().step, 1);
        assert_eq!(parse_args(&[]).unwrap().step, 8);
    }

    #[test]
    fn map_profiles_reject_bad_scale_and_image_size() {
        let good = MapProfile {
            map: "de_mirage".to_string(),
            material: "overviews/de_mirage".to_string(),
            pos_x: -3230.0,
            pos_y: 1713.0,
            scale: 5.0,
            rotate: 0.0,
            image_size: 1024,
            overview: None,
        };
        let profiles = |profile| MapProfiles {
            source: "test".to_string(),
            maps: vec![profile],
        };
        assert!(validate_map_profiles(&profiles(good.clone())).is_ok());
        for bad_scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let mut p = good.clone();
            p.scale = bad_scale;
            assert!(validate_map_profiles(&profiles(p)).is_err());
        }
        for bad_size in [0, 65536, 100000] {
            let mut p = good.clone();
            p.image_size = bad_size;
            assert!(validate_map_profiles(&profiles(p)).is_err());
        }
    }

    #[test]
    fn radar_cover_handles_empty_image_without_panic() {
        let empty = RgbaImage {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        let err = radar_cover_rate(&empty, &sample_replay().frames).unwrap_err();
        assert!(err.to_string().contains("尺寸非法"), "{err}");

        let tiny = RgbaImage {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
        };
        assert_eq!(
            radar_cover_rate(&tiny, &sample_replay().frames).unwrap(),
            100.0
        );
        let err = radar_cover_rate(&tiny, &[]).unwrap_err();
        assert!(err.to_string().contains("没有点位"), "{err}");
    }

    #[test]
    fn export_rejects_zero_or_nearly_empty_frames() {
        let mut probe = Probe {
            roster: sample_replay()
                .players
                .iter()
                .map(|p| Roster {
                    steam_id: Some(p.slot as u64),
                    controller_key: p.slot as u32,
                    slot: p.slot,
                    name: p.name.clone(),
                    team: p.team.clone(),
                })
                .collect(),
            map: "de_mirage".to_string(),
            rounds: vec![RoundAcc {
                start_tick: 65,
                end_tick: 5735,
                winner: None,
            }],
            ..Probe::default()
        };
        let err = ensure_export_usable(&probe, &[]).unwrap_err().to_string();
        assert!(
            err.contains("导出 0 帧") && err.contains("原始采样"),
            "{err}"
        );
        for _ in 0..400 {
            probe.raw_frames.push((8, Vec::new()));
        }
        let err = ensure_export_usable(&probe, &sample_replay().frames)
            .unwrap_err()
            .to_string();
        assert!(err.contains("占比过低"), "{err}");
    }
}
