/**
 * tick 同步层（纯逻辑，无 DOM）：轨内 tick ↔ 视频秒数映射、漂移计算与 seek 规划。
 *
 * 时间口径沿用单一时间基：`tick = startTick + t_seconds × tickRate`，与
 * `src/replay/types.ts`、`src/replay/tracks.ts` 同源；本模块不出现第二套换算。
 * Rust 侧 `tacticdeck-sync::TickClock`（T-06）负责以墙钟推进主时钟并吸收帧抖动，
 * 本模块只服务单路视频轨的定位决策，不持有墙钟、不播放、不读 DOM。
 */

import type { RecordingTrack } from './tracks.ts';

/**
 * 默认 seek 容差：2 tick。
 *
 * 依据：@64 tick/s 时 1 tick = 1000/64 ≈ 15.625 ms，2 tick ≈ 31.25 ms。
 * 30 fps 一帧约 33.3 ms，2 tick 不到一帧；小于这个偏差属于帧内量化抖动，
 * 不值得打断播放去 seek，只有超出才定位。60 fps 帧间隔 16.7 ms，2 tick 约合一帧半，
 * 同样在观感盲区以内。容差可由调用方按轨覆盖，但不得取负数。
 */
export const DEFAULT_TOLERANCE_TICKS = 2;

function assertTickRate(tickRate: number): void {
  if (typeof tickRate !== 'number' || !Number.isFinite(tickRate) || !Number.isInteger(tickRate) || tickRate <= 0) {
    throw new Error(`tickRate 必须是正整数，实际：${String(tickRate)}`);
  }
}

function assertTrack(track: RecordingTrack): void {
  if (
    typeof track !== 'object' ||
    track === null ||
    !Number.isInteger(track.startTick) ||
    !Number.isInteger(track.endTick) ||
    track.startTick >= track.endTick
  ) {
    throw new Error(`录像轨起止 tick 非法：${String(track?.startTick)}..${String(track?.endTick)}`);
  }
}

function assertFiniteNumber(value: number, label: string): void {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    throw new Error(`${label} 必须是有限数，实际：${String(value)}`);
  }
}

/** `videoTimeFromTick` 的返回：夹紧后的 tick、相对轨起点的秒数，以及是否被边界夹紧 */
export type VideoTimeFromTickResult = {
  /** 夹紧到 [startTick, endTick] 后的整数 tick */
  tick: number;
  /** 相对轨起点的秒数，`(tick - startTick) / tickRate` */
  seconds: number;
  /** 原始目标 tick 是否被边界夹紧 */
  clamped: boolean;
};

/**
 * tick → 视频时间：把共享时间基上的目标 tick 换算成该轨 `<video>` 的 `currentTime` 秒数。
 * 目标落在轨外时夹紧到端点，并在结果里标出 `clamped`，调用方据此判断是否越界。
 */
export function videoTimeFromTick(
  track: RecordingTrack,
  tick: number,
  tickRate: number,
): VideoTimeFromTickResult {
  assertTrack(track);
  assertTickRate(tickRate);
  assertFiniteNumber(tick, 'tick');

  const rounded = Math.round(tick);
  const clampedTick = Math.min(Math.max(track.startTick, rounded), track.endTick);
  const seconds = (clampedTick - track.startTick) / tickRate;
  return { tick: clampedTick, seconds, clamped: clampedTick !== rounded };
}

/** `tickFromVideoTime` 的返回：整数 tick、未取整原始 tick、tick 与毫秒残差 */
export type TickFromVideoTimeResult = {
  /** 四舍五入后的整数 tick */
  tick: number;
  /** 未取整的原始 tick（含小数部分） */
  rawTick: number;
  /** 取整残差（tick），绝对值 ≤ 0.5 */
  residualTicks: number;
  /** 取整残差（毫秒），按 `1000 / tickRate` 折算 */
  residualMs: number;
};

/**
 * 视频时间 → tick：`startTick + currentTime × tickRate`。
 * 视频元素只能给秒数，这里四舍五入回整数 tick，并保留小数残差供漂移计算对账。
 */
export function tickFromVideoTime(
  track: RecordingTrack,
  currentTimeSeconds: number,
  tickRate: number,
): TickFromVideoTimeResult {
  assertTrack(track);
  assertTickRate(tickRate);
  assertFiniteNumber(currentTimeSeconds, 'currentTimeSeconds');
  if (currentTimeSeconds < 0) {
    throw new Error(`currentTimeSeconds 不能为负，实际：${String(currentTimeSeconds)}`);
  }

  const rawTick = track.startTick + currentTimeSeconds * tickRate;
  const tick = Math.round(rawTick);
  const residualTicks = rawTick - tick;
  return {
    tick,
    rawTick,
    residualTicks,
    residualMs: (residualTicks * 1000) / tickRate,
  };
}

/** 漂移结果：正数表示视频落后于回放主时钟 */
export type Drift = {
  /** `replayTick - videoTick`，正数=视频落后，单位 tick */
  driftTicks: number;
  /** 毫秒差，`driftTicks × 1000 / tickRate`，正数=视频落后 */
  driftMs: number;
};

/**
 * 漂移计算：主时钟 tick 与视频当前 tick 的差，同时给 tick 与毫秒双口径。
 * 本函数只做减法与折算，不判断是否该校正；校正决策见 `planSeek`。
 */
export function computeDrift(replayTick: number, videoTick: number, tickRate: number): Drift {
  assertTickRate(tickRate);
  assertFiniteNumber(replayTick, 'replayTick');
  assertFiniteNumber(videoTick, 'videoTick');

  const driftTicks = replayTick - videoTick;
  return { driftTicks, driftMs: (driftTicks * 1000) / tickRate };
}

/** `planSeek` 的返回：是否 seek、目标位置、漂移与边界状态 */
export type SeekPlan = {
  /** 超容差才需要 seek；容差内不动视频元素 */
  needsSeek: boolean;
  /** `|driftTicks| > toleranceTicks` */
  outOfTolerance: boolean;
  /** 目标 tick（已按轨边界夹紧） */
  targetTick: number;
  /** 目标 `currentTime` 秒数（已按轨边界夹紧） */
  targetSeconds: number;
  /** 目标 tick 是否落在本轨 [startTick, endTick] 内 */
  inBounds: boolean;
  driftTicks: number;
  driftMs: number;
  toleranceTicks: number;
};

/**
 * 暂停态定位决策（VideoBar 使用）：是否应把 `<video>` 写到目标秒。
 *
 * - `sourceChanged` 为 true 表示 `<video>` 刚换了 src（切主）：React 先换 src 再跑 effect，
 *   此刻 `currentTime` 仍是旧轨残留值，用它与目标秒比较会误判为「已在目标位置」而跳过写入，
 *   新视频会从 0 起播静默失同步——因此换源后必须无条件 seek（C-03）；
 * - 同源内按容差守卫：差值不超 `toleranceSeconds` 不动元素，避免暂停态每帧无谓 seek。
 *   容差建议由 sync 层口径换算：`DEFAULT_TOLERANCE_TICKS / tickRate`（2 tick ≈ 31.25 ms @64）。
 */
export function shouldSeekOnPause(input: {
  sourceChanged: boolean;
  currentTime: number;
  targetSeconds: number;
  toleranceSeconds: number;
}): boolean {
  assertFiniteNumber(input.currentTime, 'currentTime');
  assertFiniteNumber(input.targetSeconds, 'targetSeconds');
  assertFiniteNumber(input.toleranceSeconds, 'toleranceSeconds');
  if (input.toleranceSeconds < 0) {
    throw new Error(`容差秒数不能为负，实际：${String(input.toleranceSeconds)}`);
  }
  if (input.sourceChanged) return true;
  return Math.abs(input.currentTime - input.targetSeconds) > input.toleranceSeconds;
}

/**
 * seek 规划：对比视频当前 tick 与主时钟目标 tick，决定要不要定位、定位到哪一秒。
 *
 * - 容差内（`|drift| ≤ toleranceTicks`）：`needsSeek = false`，目标秒数仍算出但不动元素；
 * - 超容差：`needsSeek = true`，目标秒数由 `videoTimeFromTick` 夹紧到轨端点；
 * - 目标在轨外：`inBounds = false`，仍给出端点位置，由上层决定是否切轨。
 *
 * `currentVideoTick` 由调用方把 `<video>.currentTime` 经 `tickFromVideoTime` 换算后传入，
 * 本模块不读 DOM。
 */
export function planSeek(
  track: RecordingTrack,
  currentVideoTick: number,
  targetTick: number,
  tickRate: number,
  toleranceTicks: number = DEFAULT_TOLERANCE_TICKS,
): SeekPlan {
  assertTrack(track);
  assertTickRate(tickRate);
  assertFiniteNumber(currentVideoTick, 'currentVideoTick');
  assertFiniteNumber(targetTick, 'targetTick');
  if (!Number.isInteger(toleranceTicks) || toleranceTicks < 0) {
    throw new Error(`容差必须是非负整数 tick，实际：${String(toleranceTicks)}`);
  }

  const inBounds = targetTick >= track.startTick && targetTick <= track.endTick;
  const time = videoTimeFromTick(track, targetTick, tickRate);
  const drift = computeDrift(targetTick, currentVideoTick, tickRate);
  const outOfTolerance = Math.abs(drift.driftTicks) > toleranceTicks;

  return {
    needsSeek: outOfTolerance,
    outOfTolerance,
    targetTick: time.tick,
    targetSeconds: time.seconds,
    inBounds,
    driftTicks: drift.driftTicks,
    driftMs: drift.driftMs,
    toleranceTicks,
  };
}
