import { test } from 'bun:test';

import {
  computeDrift,
  planSeek,
  tickFromVideoTime,
  videoTimeFromTick,
  DEFAULT_TOLERANCE_TICKS,
} from '../src/replay/sync.ts';
import type { RecordingTrack } from '../src/replay/tracks.ts';

/** 固定轨：startTick 100 .. endTick 420，@64 tick/s，共 5 秒 */
function buildTrack(): RecordingTrack {
  return { slot: 1, cover: 'a.webp', video: 'a.mp4', startTick: 100, endTick: 420 };
}

const TICK_RATE = 64;

function expectThrow(fn: () => void, snippet: string): void {
  try {
    fn();
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    if (!message.includes(snippet)) {
      throw new Error(`错误信息应包含「${snippet}」，实际：${message}`);
    }
    return;
  }
  throw new Error(`应拒绝非法输入：${snippet}`);
}

/** 模拟给定帧率的帧时间网格：回放 tick 逐 tick 推进，找最近视频帧，量化误差双口径 */
function gridMaxError(fps: number, tickRate: number, durationSec: number) {
  const frameMs = 1000 / fps;
  const tickMs = 1000 / tickRate;
  let maxErrTicks = 0;
  let maxErrMs = 0;
  const steps = Math.round(durationSec * tickRate);
  for (let tick = 0; tick <= steps; tick += 1) {
    const ms = (tick / tickRate) * 1000;
    const nearestFrameMs = Math.round(ms / frameMs) * frameMs;
    const errMs = Math.abs(ms - nearestFrameMs);
    const errTicks = errMs / tickMs;
    if (errTicks > maxErrTicks) maxErrTicks = errTicks;
    if (errMs > maxErrMs) maxErrMs = errMs;
  }
  return { maxErrTicks, maxErrMs };
}

test('量化误差：30 fps 帧网格在 64 tick/s 下最大偏差 ≤ 2 tick（≤ 32 ms）', () => {
  const err = gridMaxError(30, TICK_RATE, 5);
  console.log(`30fps 最大量化误差：${err.maxErrTicks.toFixed(3)} tick / ${err.maxErrMs.toFixed(2)} ms`);
  if (err.maxErrTicks > 2) throw new Error(`30fps 最大误差 ${err.maxErrTicks.toFixed(3)} tick 超过 2 tick`);
  if (err.maxErrMs > 32) throw new Error(`30fps 最大误差 ${err.maxErrMs.toFixed(2)} ms 超过 32 ms`);
});

test('量化误差：60 fps 帧网格在 64 tick/s 下最大偏差 ≤ 1 tick', () => {
  const err = gridMaxError(60, TICK_RATE, 5);
  console.log(`60fps 最大量化误差：${err.maxErrTicks.toFixed(3)} tick / ${err.maxErrMs.toFixed(2)} ms`);
  if (err.maxErrTicks > 1) throw new Error(`60fps 最大误差 ${err.maxErrTicks.toFixed(3)} tick 超过 1 tick`);
});

test('往返映射：tick → 秒 → tick 误差 ≤ 1 tick', () => {
  const track = buildTrack();
  let maxRoundTrip = 0;
  for (let tick = track.startTick; tick <= track.endTick; tick += 7) {
    const { seconds } = videoTimeFromTick(track, tick, TICK_RATE);
    const back = tickFromVideoTime(track, seconds, TICK_RATE).tick;
    const gap = Math.abs(back - tick);
    if (gap > maxRoundTrip) maxRoundTrip = gap;
    if (gap > 1) throw new Error(`tick ${tick} 往返后偏 ${gap} tick`);
  }
  console.log(`往返映射最大偏差：${maxRoundTrip} tick`);
});

test('边界：startTick 之前与 endTick 之后夹紧到端点，并标出 clamped', () => {
  const track = buildTrack();

  const before = videoTimeFromTick(track, track.startTick - 50, TICK_RATE);
  if (before.tick !== track.startTick) throw new Error('起点前应夹紧到 startTick');
  if (before.seconds !== 0) throw new Error('起点夹紧后秒数应为 0');
  if (!before.clamped) throw new Error('起点夹紧应标记 clamped');

  const after = videoTimeFromTick(track, track.endTick + 80, TICK_RATE);
  if (after.tick !== track.endTick) throw new Error('终点后应夹紧到 endTick');
  const maxSeconds = (track.endTick - track.startTick) / TICK_RATE;
  if (Math.abs(after.seconds - maxSeconds) > 1e-9) throw new Error('终点夹紧后秒数应等于轨长');
  if (!after.clamped) throw new Error('终点夹紧应标记 clamped');

  // 视频 0 秒对应轨起点 tick
  const atZero = tickFromVideoTime(track, 0, TICK_RATE);
  if (atZero.tick !== track.startTick) throw new Error('currentTime=0 应映射回 startTick');
});

test('非法输入：tickRate 非正整数、起止反序、负秒数、负容差均抛错', () => {
  const track = buildTrack();
  expectThrow(() => videoTimeFromTick(track, 200, 0), '正整数');
  expectThrow(() => videoTimeFromTick(track, 200, -4), '正整数');
  expectThrow(() => videoTimeFromTick(track, 200, 1.5), '正整数');
  expectThrow(() => videoTimeFromTick(track, 200, NaN), '正整数');
  expectThrow(() => tickFromVideoTime(track, -1, TICK_RATE), '不能为负');
  expectThrow(
    () => planSeek({ ...track, startTick: 400, endTick: 100 }, 200, 200, TICK_RATE),
    '起止 tick 非法',
  );
  expectThrow(() => planSeek(track, 200, 200, TICK_RATE, -1), '非负整数');
});

test('漂移：64 tick @64 tick/s = 1000 ms，方向与符号一致', () => {
  const behind = computeDrift(200, 136, TICK_RATE);
  if (behind.driftTicks !== 64) throw new Error(`落后 tick 应为 64，实际 ${behind.driftTicks}`);
  if (Math.abs(behind.driftMs - 1000) > 1e-9) throw new Error(`落后毫秒应为 1000，实际 ${behind.driftMs}`);

  const ahead = computeDrift(136, 200, TICK_RATE);
  if (ahead.driftTicks !== -64) throw new Error(`超前 tick 应为 -64，实际 ${ahead.driftTicks}`);
  if (Math.abs(ahead.driftMs + 1000) > 1e-9) throw new Error(`超前毫秒应为 -1000，实际 ${ahead.driftMs}`);
});

test('planSeek：容差内不 seek；恰好等于容差不 seek；超容差才 seek 并给目标秒数', () => {
  const track = buildTrack();

  const aligned = planSeek(track, 200, 200, TICK_RATE);
  if (aligned.needsSeek || aligned.outOfTolerance) throw new Error('完全对齐时不应 seek');
  if (Math.abs(aligned.targetSeconds - (200 - track.startTick) / TICK_RATE) > 1e-9) {
    throw new Error('目标秒数应按公式折算');
  }

  const within = planSeek(track, 199, 200, TICK_RATE);
  if (within.needsSeek) throw new Error('偏差 1 tick 在默认容差内，不应 seek');

  const boundary = planSeek(track, 200 - DEFAULT_TOLERANCE_TICKS, 200, TICK_RATE);
  if (boundary.needsSeek) throw new Error('偏差恰好等于容差不应 seek（判定为严格大于）');

  const beyond = planSeek(track, 197, 200, TICK_RATE);
  if (!beyond.needsSeek || !beyond.outOfTolerance) throw new Error('偏差 3 tick 超出容差，应 seek');
  if (beyond.driftTicks !== 3) throw new Error(`漂移应为 3 tick，实际 ${beyond.driftTicks}`);
  if (Math.abs(beyond.targetSeconds - (200 - track.startTick) / TICK_RATE) > 1e-9) {
    throw new Error('seek 目标秒数应指向 200 tick');
  }

  // 容差收紧到 0：1 tick 偏差也要 seek
  const tight = planSeek(track, 199, 200, TICK_RATE, 0);
  if (!tight.needsSeek) throw new Error('容差 0 时 1 tick 偏差也应 seek');
});

test('planSeek：目标在轨外时标记 inBounds=false，并夹紧到端点位置', () => {
  const track = buildTrack();

  const beforeStart = planSeek(track, 120, track.startTick - 30, TICK_RATE);
  if (beforeStart.inBounds) throw new Error('起点外目标应标记越界');
  if (beforeStart.targetTick !== track.startTick) throw new Error('越界目标应夹紧到 startTick');
  if (beforeStart.targetSeconds !== 0) throw new Error('起点端点秒数应为 0');

  const afterEnd = planSeek(track, track.endTick - 10, track.endTick + 40, TICK_RATE);
  if (afterEnd.inBounds) throw new Error('终点外目标应标记越界');
  if (afterEnd.targetTick !== track.endTick) throw new Error('越界目标应夹紧到 endTick');
});
