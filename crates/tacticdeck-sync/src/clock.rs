use std::time::Duration;

/// 默认 tick 率（CS2 官方服务器）
pub const DEFAULT_TICK_RATE: f64 = 64.0;
/// 允许的最大 tick 率：覆盖 CS2 常见 24/64/128 并留有充分余量，挡住 inf/NaN 污染
pub const MAX_TICK_RATE: f64 = 1000.0;
/// G2 的容差：连续 3 分钟，播放头与墙钟偏差 < 100 ms
#[cfg_attr(not(test), allow(dead_code))]
pub const DRIFT_BUDGET: Duration = Duration::from_millis(100);
/// 偏差超过这个 tick 数才一次性对齐；否则按 5% 慢慢吃回去
///
/// 取 3 tick（64 tick/s 下约 47 ms）是为了高于正常渲染抖动（±20 ms），
/// 避免“每帧都被判定为大偏差”导致播放一顿一顿。
const SNAP_THRESHOLD_TICKS: f64 = 3.0;

/// 主时钟：以墙钟为参照推进 tick，并吸收渲染帧抖动
///
/// 模型很简单：
/// - 每帧把 `delta` 乘上「倍速 × tick 率」累到 `tick`；
/// - 同时记 `anchor_tick + 锚点以来的墙钟时间` 作为「理论上应该在的 tick」；
/// - 两者差得太远就往回拉一小步，避免随机抖动一路累积成秒级漂移。
#[derive(Debug, Clone)]
pub struct TickClock {
    tick_rate: f64,
    playback_rate: f64,
    tick: f64,
    anchor_tick: f64,
    anchor_time: Duration,
    playing: bool,
    #[cfg(test)]
    snap_count: usize,
    #[cfg(test)]
    smooth_count: usize,
    #[cfg(test)]
    fallback_count: usize,
}

impl TickClock {
    /// 按给定 tick 率建一个停在 0 tick、暂停状态的钟
    #[must_use]
    pub fn new(tick_rate: f64) -> Self {
        Self {
            tick_rate: sanitize_rate(tick_rate),
            playback_rate: 1.0,
            tick: 0.0,
            anchor_tick: 0.0,
            anchor_time: Duration::ZERO,
            playing: false,
            #[cfg(test)]
            snap_count: 0,
            #[cfg(test)]
            smooth_count: 0,
            #[cfg(test)]
            fallback_count: 0,
        }
    }

    /// 当前 tick 率（构造时会过滤掉 0 / NaN / 负数 / 超上界值）
    #[must_use]
    pub fn tick_rate(&self) -> f64 {
        self.tick_rate
    }

    /// 当前倍速
    #[must_use]
    pub fn playback_rate(&self) -> f64 {
        self.playback_rate
    }

    /// 是否在走
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// 播放头所在 tick（取整；四舍五入而不是截断，避免总差半帧）
    #[must_use]
    pub fn current_tick(&self) -> u32 {
        let rounded = self.tick.round();
        if !rounded.is_finite() || rounded <= 0.0 {
            0
        } else {
            rounded.min(f64::from(u32::MAX)) as u32
        }
    }

    /// 播放头的小数位置（0..1），视频 seek 时用
    #[must_use]
    pub fn fractional_tick(&self) -> f64 {
        if !self.tick.is_finite() {
            return 0.0;
        }
        self.tick - self.tick.floor()
    }

    /// 从播放 / 暂停时刻起算，理论上现在应该在的 tick
    #[must_use]
    pub fn target_tick(&self, now: Duration) -> f64 {
        if !self.playing {
            return self.tick;
        }
        let elapsed = now.saturating_sub(self.anchor_time).as_secs_f64();
        self.anchor_tick + elapsed * self.playback_rate * self.tick_rate
    }

    /// 当前 tick 与墙钟的偏差（正数=跑快了），单位 tick
    #[must_use]
    pub fn drift_ticks(&self, now: Duration) -> f64 {
        self.tick - self.target_tick(now)
    }

    /// 从暂停切入播放：以当前 tick 为锚点
    pub fn play(&mut self, now: Duration) {
        if self.playing {
            return;
        }
        self.playing = true;
        self.reanchor(now);
    }

    /// 暂停：钉住当前平滑后的 tick，并以该位置重新锚定到 `now`
    pub fn pause(&mut self, now: Duration) {
        if !self.playing {
            return;
        }
        self.playing = false;
        self.reanchor(now);
    }

    /// 跳到某个 tick（播放中跳转也会重设锚点）
    pub fn seek(&mut self, tick: u32, now: Duration) {
        self.tick = f64::from(tick);
        self.reanchor(now);
    }

    /// 改倍速：钉住当前平滑后的 tick，以新倍速从 `now` 重新起算，不跳到墙钟目标值
    pub fn set_playback_rate(&mut self, rate: f64, now: Duration) {
        self.playback_rate = sanitize_playback_rate(rate);
        self.reanchor(now);
    }

    /// 每帧推进；`delta` 是上一帧到这一帧的墙钟差，`now` 是本帧的墙钟时刻
    ///
    /// 返回推进后的 tick（浮点），方便上层直接插值。
    pub fn advance(&mut self, delta: Duration, now: Duration) -> f64 {
        if self.playing {
            let step = delta.as_secs_f64() * self.playback_rate * self.tick_rate;
            let next = self.tick + step;
            let target = self.target_tick(now);
            let drift = target - next;
            let candidate = if !drift.is_finite() {
                target
            } else if drift.abs() > SNAP_THRESHOLD_TICKS {
                // 偏差超过 3 tick（64 tick/s 下约 47 ms）就一次性对齐（多半是掉帧 / 断点调试），
                // 小偏差每帧只吃 5%，播放观感更顺，但 3 分钟内足以收敛。
                // 阈值不能只取 1 tick：正常帧间隔抖动就有 ±20 ms，1 tick 会被频繁误触发。
                #[cfg(test)]
                {
                    self.snap_count += 1;
                }
                next + drift
            } else {
                #[cfg(test)]
                {
                    self.smooth_count += 1;
                }
                next + drift * 0.05
            };
            let safe = if candidate.is_finite() {
                candidate.max(0.0)
            } else {
                // 兜底回退到锚点 tick，避免 NaN / inf 永久污染播放头
                #[cfg(test)]
                {
                    self.fallback_count += 1;
                }
                if self.anchor_tick.is_finite() {
                    self.anchor_tick.max(0.0)
                } else {
                    0.0
                }
            };
            self.tick = safe;
        }
        self.tick
    }

    /// 给某一路视频算补偿倍速：让它在 2 秒内把与主时钟的差距吃回去
    ///
    /// 视频条用得上——某一路 POV 落后主时钟 30 tick 时，这一路就该以略大于 1 的倍速追上来。
    /// 注意补偿量是叠加在**绝对**倍速上的：2 秒内补齐 `drift` tick 需要
    /// `2 × (r - playback_rate) × tick_rate = drift`，所以返回的是绝对值而不是倍率。
    #[must_use]
    pub fn rate_to_close(&self, track_tick: f64) -> f64 {
        let drift = self.tick - track_tick;
        sanitize_playback_rate(self.playback_rate + drift / (2.0 * self.tick_rate))
    }

    fn reanchor(&mut self, now: Duration) {
        self.anchor_tick = self.tick;
        self.anchor_time = now;
    }

    #[cfg(test)]
    fn correction_counts(&self) -> (usize, usize, usize) {
        (self.snap_count, self.smooth_count, self.fallback_count)
    }

    #[cfg(test)]
    fn tick_value(&self) -> f64 {
        self.tick
    }
}

fn sanitize_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 && rate <= MAX_TICK_RATE {
        rate
    } else {
        DEFAULT_TICK_RATE
    }
}

fn sanitize_playback_rate(rate: f64) -> f64 {
    if rate.is_finite() {
        rate.clamp(0.05, 16.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_TICK_RATE, DRIFT_BUDGET, MAX_TICK_RATE, TickClock};
    use std::time::Duration;

    /// 3 分钟、60 fps、真实帧间隔带 ±20 ms 抖动的序列（并周期性插入一次 250 ms 掉帧）
    fn simulate(minutes: u64) -> Vec<Duration> {
        let fps = 60u64;
        let frames = minutes * 60 * fps;
        let base = 1_000_000.0 / fps as f64; // 16.67 ms
        (0..frames)
            .map(|i| {
                // 用一个确定性伪随机，测试可复现
                let noise = ((i as f64 * 12.9898).sin() * 43758.5453).fract();
                let jitter = (noise - 0.5) * 40_000.0; // ±20 ms = ±20_000 µs
                if i > 0 && i % (fps * 60) == 0 {
                    // 每分钟一次 250 ms 卡顿，确保 snap 校正分支被真实覆盖
                    Duration::from_micros((base + 250_000.0) as u64)
                } else {
                    Duration::from_micros((base + jitter).max(1.0) as u64)
                }
            })
            .collect()
    }

    #[test]
    fn starts_paused_at_zero() {
        let clock = TickClock::new(64.0);
        assert_eq!(clock.current_tick(), 0);
        assert!(!clock.is_playing());
        assert_eq!(clock.tick_rate(), 64.0);
    }

    #[test]
    fn advances_at_wall_clock_rate() {
        let mut clock = TickClock::new(64.0);
        clock.play(Duration::ZERO);
        let mut now = Duration::ZERO;
        for _ in 0..64 * 60 {
            now += Duration::from_millis(16);
            clock.advance(Duration::from_millis(16), now);
        }
        // 3840 帧 × 16 ms ≈ 61.4 s ≈ 3932 tick
        let wall_clock_ticks = now.as_secs_f64() * 64.0;
        assert!(
            (f64::from(clock.current_tick()) - wall_clock_ticks).abs() < 40.0,
            "tick = {}，墙钟应约 {wall_clock_ticks}",
            clock.current_tick()
        );
    }

    #[test]
    fn honors_playback_rate() {
        let mut clock = TickClock::new(64.0);
        clock.play(Duration::ZERO);
        clock.set_playback_rate(2.0, Duration::ZERO);
        clock.advance(Duration::from_secs(5), Duration::from_secs(5));
        // 5 s × 2 倍 × 64 tick = 640
        assert!((f64::from(clock.current_tick()) - 640.0).abs() < 5.0);
    }

    #[test]
    fn seek_and_pause_hold_position() {
        let mut clock = TickClock::new(64.0);
        clock.seek(1234, Duration::from_secs(1));
        assert_eq!(clock.current_tick(), 1234);
        clock.play(Duration::from_secs(1));
        clock.advance(Duration::from_secs(1), Duration::from_secs(2));
        clock.pause(Duration::from_secs(2));
        let paused = clock.current_tick();
        // 暂停后再怎么推进都不该动
        clock.advance(Duration::from_secs(3), Duration::from_secs(5));
        assert_eq!(clock.current_tick(), paused);
    }

    /// G2 的核心回归：3 分钟抖动播放后，播放头与墙钟偏差 < 100 ms
    #[test]
    fn three_minutes_jittery_playback_stays_within_budget() {
        let mut clock = TickClock::new(64.0);
        clock.play(Duration::ZERO);
        // 推进步长固定为标称帧耗时；墙钟 now 独立累加带 ±20 ms 抖动的真实间隔
        let nominal_delta = Duration::from_micros((1_000_000.0 / 60.0) as u64);
        let mut now = Duration::ZERO;
        let mut max_drift_ticks = 0.0_f64;
        for real_step in simulate(3) {
            now += real_step;
            clock.advance(nominal_delta, now);
            max_drift_ticks = max_drift_ticks.max(clock.drift_ticks(now).abs());
        }
        let (snaps, smooths, fallbacks) = clock.correction_counts();
        assert!(snaps > 0, "3 分钟模拟必须至少触发一次 snap 分支");
        assert!(smooths > 0, "3 分钟模拟必须至少触发一次 5% 平滑分支");
        assert_eq!(fallbacks, 0, "正常时钟不该触发非有限值兜底");
        let drift_seconds = clock.drift_ticks(now).abs() / 64.0;
        let budget_seconds = DRIFT_BUDGET.as_secs_f64();
        assert!(
            drift_seconds < budget_seconds,
            "3 分钟后偏差 {drift_seconds:.4}s（{:.2} tick），超出 {}s",
            clock.drift_ticks(now),
            budget_seconds
        );
        let max_drift_seconds = max_drift_ticks / 64.0;
        assert!(
            max_drift_seconds < 0.3,
            "3 分钟内最大瞬时偏差 {max_drift_seconds:.4}s 超出 300 ms 上界"
        );
    }

    #[test]
    fn suggests_correction_when_behind() {
        let mut clock = TickClock::new(64.0);
        clock.play(Duration::ZERO);
        // 主时钟推进 2 s（128 tick），某一路视频还停在 64 tick：落后 1 s
        clock.advance(Duration::from_secs(2), Duration::from_secs(2));
        let suggested = clock.rate_to_close(64.0);
        assert!(
            suggested > 1.05,
            "落后时应给出明显大于 1 的补偿倍速，实际 {suggested}"
        );
        // 视频超前时反过来要减速
        let slower = clock.rate_to_close(clock.target_tick(Duration::from_secs(4)) + 128.0);
        assert!(slower < 1.0, "超前时应小于 1，实际 {slower}");
    }

    /// 补偿倍速是绝对倍速：2 倍速下落后 1 秒，应给 3 倍而不是 4 倍
    #[test]
    fn rate_to_close_is_absolute_at_non_default_speed() {
        let mut clock = TickClock::new(64.0);
        clock.play(Duration::ZERO);
        clock.set_playback_rate(2.0, Duration::ZERO);
        clock.advance(Duration::from_secs(2), Duration::from_secs(2));
        let behind = f64::from(clock.current_tick()) - 128.0; // 落后 2 秒 = 128 tick
        let suggested = clock.rate_to_close(behind);
        // 2 秒补齐 128 tick：2 + 128/(2*64) = 3.0
        assert!(
            (suggested - 3.0).abs() < 0.01,
            "2 倍速下的补偿应是 3.0，实际 {suggested}"
        );
    }

    /// 2~3 tick 的小偏差（约 31~47 ms）应被慢慢吃掉，而不是判定为大偏差一次性 snap
    #[test]
    fn small_jitter_is_smoothed_not_snapped() {
        let mut clock = TickClock::new(64.0);
        clock.play(Duration::ZERO);
        // 这一帧没有推进 delta，但墙钟走了 40 ms：理论落后 2.56 tick
        let now = Duration::from_millis(40);
        clock.advance(Duration::ZERO, now);
        let target = clock.target_tick(now);
        assert!(target > 2.0, "构造的落后量应大于 2 tick，实际 {target}");
        assert!(
            f64::from(clock.current_tick()) < target - 1.0,
            "2.5 tick 的小偏差不该被一次性对齐：tick {} / target {target}",
            clock.current_tick()
        );
    }

    // --- #51：tick_rate 上界与非有限值防护 ---

    #[test]
    fn sanitizes_extreme_tick_rates() {
        for bad in [
            0.0,
            -64.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1e308,
            MAX_TICK_RATE + 1.0,
        ] {
            assert_eq!(TickClock::new(bad).tick_rate(), DEFAULT_TICK_RATE, "{bad}");
        }
        assert_eq!(TickClock::new(128.0).tick_rate(), 128.0);
        assert_eq!(TickClock::new(MAX_TICK_RATE).tick_rate(), MAX_TICK_RATE);
    }

    #[test]
    fn huge_rate_never_poisons_clock_with_nan_or_inf() {
        let mut clock = TickClock::new(1e308);
        assert_eq!(clock.tick_rate(), DEFAULT_TICK_RATE);
        clock.play(Duration::ZERO);
        let mut now = Duration::ZERO;
        for _ in 0..120 {
            now += Duration::from_millis(16);
            let tick = clock.advance(Duration::from_millis(16), now);
            assert!(tick.is_finite(), "tick 不能变成 NaN/inf");
            assert!(clock.fractional_tick().is_finite());
            assert!(clock.drift_ticks(now).is_finite());
            assert!(clock.rate_to_close(tick - 10.0).is_finite());
        }
        assert!(
            (clock.drift_ticks(now).abs() / 64.0) < DRIFT_BUDGET.as_secs_f64(),
            "异常 tick_rate 仍应恢复正常漂移预算"
        );
    }

    // --- #69：pause / set_playback_rate 不跳到 target_tick ---

    #[test]
    fn pause_and_rate_change_pin_smooth_tick_not_wall_clock_target() {
        let mut clock = TickClock::new(64.0);
        clock.play(Duration::ZERO);
        let now = Duration::from_millis(40);
        // 人为落后 2.56 tick：target_tick 与平滑后的 self.tick 之间有残余偏差
        clock.advance(Duration::ZERO, now);
        let smooth = clock.tick_value();
        let target = clock.target_tick(now);
        assert!(target - smooth > 2.0, "应构造出 >2 tick 的残余偏差");

        clock.pause(now);
        assert!(
            (clock.tick_value() - smooth).abs() < 1e-9,
            "pause 不应把播放头跳到墙钟目标值 {} vs {}",
            clock.tick_value(),
            target
        );
        assert!(
            clock.drift_ticks(now).abs() < 1e-9,
            "pause 应以当前 tick 重新锚定到 now"
        );

        clock.play(now);
        clock.set_playback_rate(2.0, now);
        assert!(
            (clock.tick_value() - smooth).abs() < 1e-9,
            "set_playback_rate 不应跳变"
        );
        assert_eq!(clock.playback_rate(), 2.0);
        assert!(clock.drift_ticks(now).abs() < 1e-9);
    }
}
