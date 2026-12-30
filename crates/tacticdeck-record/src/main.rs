//! `tacticdeck-record` 可执行入口：阶段一只提供 `--self-test`，在不触碰真实录像、
//! 不发起任何真实采集的前提下，跑一遍编排与元数据的纯逻辑自检。
//!
//! 退出码（统一语义）：全部通过 0；自检任一项失败 1；CLI 参数错误（含非 UTF-8）2。

use std::ffi::OsString;
use std::process::ExitCode;
use tacticdeck_record::{
    Collector, CollectorError, FakeClock, HANDOFF_BUDGET_MS, HandoffFailure, HandoffMachine,
    HandoffOutcome, PassRequest, RecordMetadata, RecordStep, RecordingInterval, ReplaySummary,
    ScriptedParser, TICK_ALIGNMENT_TOLERANCE, UndecidedCollector, check_first_frame_alignment,
    metadata_file_name, parse_metadata_round, parse_video_file_name, pass_specs, plan_round,
    video_file_name,
};

const EXIT_OK: u8 = 0;
const EXIT_SELF_TEST_FAILED: u8 = 1;
const EXIT_BAD_ARGS: u8 = 2;

/// CLI 解析结果：要么跑自检，要么返回参数错误文案（统一以退出码 2 退出）
#[derive(Debug, Clone, PartialEq, Eq)]
enum CliCommand {
    SelfTest,
    Error(String),
}

/// 使用 `args_os` 解析参数，避免非 UTF-8 参数触发 `env::args()` panic。
fn parse_cli<I>(args: I) -> CliCommand
where
    I: IntoIterator<Item = OsString>,
{
    let args: Vec<OsString> = args.into_iter().collect();
    match args.as_slice() {
        [] => CliCommand::Error("用法：tacticdeck-record --self-test".to_string()),
        [only] if only == "--self-test" => CliCommand::SelfTest,
        [first, rest @ ..] if first == "--self-test" => {
            let tail: Vec<String> = rest
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            CliCommand::Error(format!("--self-test 不接受额外参数：{}", tail.join(" ")))
        }
        [first, ..] => CliCommand::Error(format!("未知参数：{}", first.to_string_lossy())),
    }
}

fn bad_args(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(EXIT_BAD_ARGS)
}

fn main() -> ExitCode {
    match parse_cli(std::env::args_os().skip(1)) {
        CliCommand::SelfTest => self_test(),
        CliCommand::Error(message) => bad_args(&message),
    }
}

/// 打印一条 PASS/FAIL 结果；返回是否通过，调用方据此累计失败数
fn check(label: &str, ok: bool, detail: &str) -> bool {
    if ok {
        println!("PASS: {label} — {detail}");
    } else {
        println!("FAIL: {label} — {detail}");
    }
    ok
}

fn self_test() -> ExitCode {
    let mut failures: u32 = 0;
    let mut mark = |ok: bool| {
        if !ok {
            failures += 1;
        }
    };

    // 1. 区间切分：N=3，区间 [96, 320]，锁 slots 1 / 5 / 10
    let interval = match RecordingInterval::new(96, 320) {
        Ok(interval) => interval,
        Err(error) => {
            mark(check("区间构造", false, &error.to_string()));
            return finish(failures);
        }
    };
    let specs = match pass_specs(interval, 3, &[1, 5, 10]) {
        Ok(specs) => specs,
        Err(error) => {
            mark(check("区间切分", false, &error.to_string()));
            return finish(failures);
        }
    };
    let slot_list: Vec<u8> = specs.iter().map(|spec| spec.slot).collect();
    mark(check(
        "区间切分",
        specs.len() == 3,
        &format!(
            "N={} 遍，区间 [{}, {}]，slots={slot_list:?}",
            specs.len(),
            interval.start_tick,
            interval.end_tick
        ),
    ));
    let order_ok = specs.iter().all(|spec| {
        let seek_pos = spec
            .steps
            .iter()
            .position(|step| matches!(step, RecordStep::SeekTick { .. }));
        let camera_pos = spec
            .steps
            .iter()
            .position(|step| matches!(step, RecordStep::SpecPlayer { .. }));
        matches!((seek_pos, camera_pos), (Some(i), Some(j)) if i < j)
    });
    mark(check(
        "时序：seek 早于 camera",
        order_ok,
        "每遍步骤均为 暂停4 → seek 96 → spec_mode → spec_player → 录到 320",
    ));

    // 2. 任务列表：整回合 N 遍任务（步骤 + 输出路径 + 元数据条目）
    let plan = match plan_round(
        "de_mirage",
        4,
        interval,
        3,
        &[1, 5, 10],
        "recordings/mirage-r4",
    ) {
        Ok(plan) => plan,
        Err(error) => {
            mark(check("任务列表", false, &error.to_string()));
            return finish(failures);
        }
    };
    let task_lines: Vec<String> = plan
        .tasks
        .iter()
        .map(|task| format!("slot{} → {}", task.slot, task.video_path))
        .collect();
    mark(check(
        "任务列表",
        plan.tasks.len() == 3,
        &task_lines.join("; "),
    ));
    let alignment_base = plan.interval.start_tick;
    match check_first_frame_alignment(&plan) {
        Ok(()) => mark(check(
            "首帧对齐 ±2",
            true,
            &format!(
                "{} 遍首帧均落在 tick {}（±2）",
                plan.tasks.len(),
                alignment_base
            ),
        )),
        Err(error) => mark(check("首帧对齐 ±2", false, &error.to_string())),
    }
    // 全部轨整体偏移时，以区间起点为基准必须拒绝（不能依赖首条任务自身 tick）
    let mut drifted = plan.clone();
    for task in &mut drifted.tasks {
        task.metadata_entry.first_tick = alignment_base + 154;
    }
    mark(check(
        "首帧对齐拒绝整体漂移",
        check_first_frame_alignment(&drifted).is_err(),
        &format!("全部轨首帧偏离区间起点 {alignment_base} 必须失败"),
    ));

    // 3. 命名规则：恒定、补零、非法字符清洗
    let video_slot1 = video_file_name("de_mirage", 4, 1);
    let video_slot10 = video_file_name("de_mirage", 4, 10);
    let video_round99 = video_file_name("de_mirage", 99, 1);
    let video_round100 = video_file_name("de_mirage", 100, 1);
    let metadata_name = metadata_file_name("de_mirage", 4);
    let dirty = video_file_name("de/mirage:ct?|x", 2, 8);
    let determinism = video_slot1 == video_file_name("de_mirage", 4, 1);
    let no_ambiguity = video_slot1 < video_slot10 && video_round99 < video_round100;
    let clean = ['<', '>', ':', '"', '/', '\\', '|', '?', '*']
        .iter()
        .all(|illegal| !dirty.contains(*illegal));
    let parses = parse_video_file_name(&video_round100) == Some(("de_mirage".to_string(), 100, 1))
        && parse_metadata_round(&metadata_name) == Some(("de_mirage".to_string(), 4));
    mark(check("命名恒定", determinism, &video_slot1));
    mark(check(
        "命名补零无排序歧义",
        no_ambiguity,
        &format!("{video_slot1} < {video_slot10}，{video_round99} < {video_round100}"),
    ));
    mark(check("命名清洗非法字符", clean, &dirty));
    mark(check(
        "元数据文件名",
        metadata_name == "de_mirage_round0004_meta.json" && parses,
        &metadata_name,
    ));

    // 4. 元数据 schema：校验 + JSON 往返
    let metadata = plan.to_metadata(64.0);
    match metadata.validate() {
        Ok(()) => mark(check(
            "元数据校验",
            true,
            &format!(
                "schema v{}，pass_count={}，tracks={}，区间 [{}, {}]",
                metadata.schema_version,
                metadata.pass_count,
                metadata.tracks.len(),
                metadata.start_tick,
                metadata.end_tick
            ),
        )),
        Err(error) => mark(check("元数据校验", false, &error.to_string())),
    }
    let json = serde_json::to_string_pretty(&metadata).unwrap_or_default();
    match serde_json::from_str::<RecordMetadata>(&json) {
        Ok(back) => mark(check(
            "元数据 JSON 往返",
            back == metadata,
            "序列化后读回结构一致",
        )),
        Err(error) => mark(check("元数据 JSON 往返", false, &error.to_string())),
    }
    println!("样例 tick 元数据 JSON：\n{json}");

    // 5. 非法输入必须被拒绝（不 panic）
    let rejects: Vec<(&str, bool)> = vec![
        ("N=0", pass_specs(interval, 0, &[]).is_err()),
        (
            "N=11",
            pass_specs(interval, 11, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1]).is_err(),
        ),
        ("slot 0", pass_specs(interval, 1, &[0]).is_err()),
        ("slot 11", pass_specs(interval, 1, &[11]).is_err()),
        ("重复 slot", pass_specs(interval, 2, &[3, 3]).is_err()),
        ("起点 <96", RecordingInterval::new(80, 320).is_err()),
        ("终点 ≤ 起点", RecordingInterval::new(100, 100).is_err()),
    ];
    for (label, rejected) in rejects {
        mark(check(
            &format!("非法输入拒绝：{label}"),
            rejected,
            "返回 Err，未 panic",
        ));
    }
    let mut duplicate = metadata.clone();
    duplicate.tracks[1].slot = duplicate.tracks[0].slot;
    mark(check(
        "元数据拒绝重复 slot",
        duplicate.validate().is_err(),
        "同 slot 两条轨应校验失败",
    ));

    let mut spread = metadata.clone();
    spread.tracks[1].first_tick = spread.start_tick + 154;
    mark(check(
        "元数据拒绝跨轨首帧极差超 ±2",
        spread.validate().is_err(),
        "两轨 first_tick 相差 154 应失败",
    ));
    let mut bad_seek = metadata.clone();
    bad_seek.tracks[0].seek_tick = bad_seek.start_tick + 1;
    mark(check(
        "元数据拒绝 seek_tick 偏离起点",
        bad_seek.validate().is_err(),
        "seek_tick 必须等于 start_tick",
    ));
    let mut bad_slot_file = metadata.clone();
    bad_slot_file.tracks[0].video_file = video_file_name("de_mirage", 4, 2);
    mark(check(
        "元数据拒绝 video_file 槽位不符",
        bad_slot_file.validate().is_err(),
        "_slotNN 必须与 track.slot 一致",
    ));
    let mut control_char = metadata.clone();
    control_char.tracks[0].video_file = "a\0b.mp4".to_string();
    mark(check(
        "元数据拒绝控制字符与 NUL",
        control_char.validate().is_err(),
        "含 NUL 的文件名应失败",
    ));
    let mut reserved = metadata.clone();
    reserved.tracks[0].video_file = "CON.mp4".to_string();
    mark(check(
        "元数据拒绝 Windows 保留设备名",
        reserved.validate().is_err(),
        "CON.mp4 应失败",
    ));

    // 6. 采集器占位：全部返回未决错误，文案写明待 Q-01 裁决
    let collector = UndecidedCollector;
    let capabilities = collector.capabilities();
    let request = PassRequest {
        slot: 1,
        seek_tick: interval.start_tick,
        end_tick: interval.end_tick,
        video_path: video_slot1.clone(),
    };
    let outcome = collector.record_pass(&request);
    let undecided = matches!(
        (&capabilities, &outcome),
        (
            Err(CollectorError::Undecided { .. }),
            Err(CollectorError::Undecided { .. })
        )
    );
    let message = outcome
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    mark(check(
        "采集器占位待 Q-01",
        undecided && message.contains("待 Q-01 裁决"),
        &message,
    ));

    // 7. 交接状态机（T-16）：假清单 + 假解析 + 虚拟时钟，不读墙钟、不碰真实录像
    let happy = ReplaySummary {
        first_round_start_tick: metadata.start_tick,
        player_count: 10,
        round_count: 1,
    };
    let mut machine = HandoffMachine::new(ScriptedParser::returns(happy), FakeClock::default());
    let outcome = machine.run(&metadata, 12);
    match outcome {
        HandoffOutcome::Entered {
            entry,
            summary,
            elapsed_ms,
        } => {
            let drift = metadata.start_tick.abs_diff(entry.tick);
            let ok = elapsed_ms <= HANDOFF_BUDGET_MS
                && drift <= TICK_ALIGNMENT_TOLERANCE
                && entry.tick == summary.first_round_start_tick
                && entry.round_index == 0;
            mark(check(
                "交接 — 正常路径",
                ok,
                &format!(
                    "假清单下 {elapsed_ms} ms 进入回放，tick 差 {drift}，停在 tick {}（回合 {}）",
                    entry.tick, entry.round_index
                ),
            ));
        }
        HandoffOutcome::Failed { failure, .. } => {
            mark(check("交接 — 正常路径", false, &failure.to_string()));
        }
    }

    // 7a. 解析失败 → Failed，原因原样带入且计入 parse_cost_ms；终态禁止重跑
    let mut machine = HandoffMachine::new(ScriptedParser::fails("demo 损坏"), FakeClock::default());
    let outcome = machine.run(&metadata, 2000);
    let parse_failed = matches!(
        outcome,
        HandoffOutcome::Failed {
            failure: HandoffFailure::ParseFailed { .. },
            elapsed_ms: 2000,
        }
    );
    let rerun = machine.run(&metadata, 2000);
    let terminal_guarded = matches!(
        rerun,
        HandoffOutcome::Failed {
            failure: HandoffFailure::AlreadyTerminal,
            elapsed_ms: 2000,
        }
    );
    mark(check(
        "交接 — 解析失败进 Failed",
        parse_failed && terminal_guarded,
        "解析错误原样带入失败原因，计入 2000 ms 且终态禁止重跑",
    ));

    // 7a2. round_count=0 → Failed
    let zero_round = ReplaySummary {
        round_count: 0,
        ..happy
    };
    let mut machine =
        HandoffMachine::new(ScriptedParser::returns(zero_round), FakeClock::default());
    let outcome = machine.run(&metadata, 5);
    mark(check(
        "交接 — round_count=0 进 Failed",
        matches!(
            outcome,
            HandoffOutcome::Failed {
                failure: HandoffFailure::InvalidRoundCount { actual: 0 },
                ..
            }
        ),
        "摘要回合数必须 ≥ 1",
    ));

    // 7b. tick 漂移 3 / 5 → Failed（±2 含端点之外）
    for (label, drift) in [("漂移 3", 3u32), ("漂移 5", 5u32)] {
        let summary = ReplaySummary {
            first_round_start_tick: metadata.start_tick + drift,
            player_count: 10,
            round_count: 1,
        };
        let mut machine =
            HandoffMachine::new(ScriptedParser::returns(summary), FakeClock::default());
        let outcome = machine.run(&metadata, 5);
        let bad = matches!(
            outcome,
            HandoffOutcome::Failed {
                failure: HandoffFailure::TickDrift { .. },
                ..
            }
        );
        mark(check(
            &format!("交接 — tick {label} 进 Failed"),
            bad,
            &format!("摘要 tick = 清单 tick + {drift}"),
        ));
    }

    // 7c. 9 人 → Failed（Q-06 未决：单人降级不在本轮范围）
    let nine = ReplaySummary {
        first_round_start_tick: metadata.start_tick,
        player_count: 9,
        round_count: 1,
    };
    let mut machine = HandoffMachine::new(ScriptedParser::returns(nine), FakeClock::default());
    let outcome = machine.run(&metadata, 5);
    let bad = matches!(
        outcome,
        HandoffOutcome::Failed {
            failure: HandoffFailure::PlayerCountMismatch { .. },
            ..
        }
    );
    mark(check(
        "交接 — 9 人进 Failed",
        bad,
        "十人回放前提不满足（Q-06 单人降级未决）",
    ));

    // 7d. 预算超 3000 ms（假解析耗时 3001）→ Failed
    let mut machine = HandoffMachine::new(ScriptedParser::returns(happy), FakeClock::default());
    let outcome = machine.run(&metadata, HANDOFF_BUDGET_MS + 1);
    let bad = matches!(
        outcome,
        HandoffOutcome::Failed {
            failure: HandoffFailure::BudgetExceeded { .. },
            ..
        }
    );
    mark(check(
        "交接 — 预算超 3000 ms 进 Failed",
        bad,
        "假解析耗时 3001 ms",
    ));

    finish(failures)
}

fn finish(failures: u32) -> ExitCode {
    if failures == 0 {
        println!("self-test 全部通过");
        ExitCode::from(EXIT_OK)
    } else {
        println!("self-test 有 {failures} 项失败");
        ExitCode::from(EXIT_SELF_TEST_FAILED)
    }
}

#[cfg(test)]
mod tests {
    use super::{CliCommand, parse_cli};
    use std::ffi::OsString;

    #[test]
    fn cli_rejects_missing_and_extra_args_with_error_message() {
        assert!(matches!(parse_cli([]), CliCommand::Error(_)));
        assert_eq!(
            parse_cli([OsString::from("--self-test")]),
            CliCommand::SelfTest
        );
        match parse_cli([OsString::from("--self-test"), OsString::from("extra")]) {
            CliCommand::Error(message) => {
                assert!(message.contains("--self-test 不接受额外参数"), "{message}");
                assert!(message.contains("extra"), "{message}");
            }
            CliCommand::SelfTest => panic!("多余尾参必须报错"),
        }
        match parse_cli([OsString::from("--unknown")]) {
            CliCommand::Error(message) => assert!(message.contains("未知参数"), "{message}"),
            CliCommand::SelfTest => panic!("未知参数必须报错"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn cli_accepts_non_utf8_arguments_without_panic() {
        use std::os::windows::ffi::OsStringExt;
        // 未配对代理项：合法 OsString，但不是合法 UTF-8/UTF-16 文本
        let invalid = OsString::from_wide(&[0xD800]);
        match parse_cli([invalid.clone()]) {
            CliCommand::Error(message) => assert!(message.contains("未知参数"), "{message}"),
            CliCommand::SelfTest => panic!("非 UTF-8 参数必须报错"),
        }
        match parse_cli([OsString::from("--self-test"), invalid]) {
            CliCommand::Error(message) => {
                assert!(message.contains("--self-test 不接受额外参数"), "{message}");
            }
            CliCommand::SelfTest => panic!("非 UTF-8 尾参必须报错"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn cli_accepts_non_utf8_arguments_without_panic() {
        use std::os::unix::ffi::OsStringExt;
        let invalid = OsString::from_vec(vec![0xff, 0xfe]);
        match parse_cli([invalid.clone()]) {
            CliCommand::Error(message) => assert!(message.contains("未知参数"), "{message}"),
            CliCommand::SelfTest => panic!("非 UTF-8 参数必须报错"),
        }
        match parse_cli([OsString::from("--self-test"), invalid]) {
            CliCommand::Error(message) => {
                assert!(message.contains("--self-test 不接受额外参数"), "{message}");
            }
            CliCommand::SelfTest => panic!("非 UTF-8 尾参必须报错"),
        }
    }
}
