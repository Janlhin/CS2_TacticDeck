/**
 * src/replay 纯函数单测：覆盖 #42/#43/#53/#54/#79/#83/#84 与协同项 #74/#75。
 * 放在本域内，不改 tests/（另一域所有）。
 */
import { mock, test } from 'bun:test';

import { buildSampleReplay } from './fixture.ts';
import { directionVector } from './geometry.ts';
import { firstReplay, isUsableEntry, listLibrary, parseReplayPayload, type LibraryEntry } from './library.ts';
import {
  formatSeconds,
  frameAt,
  heatGrid,
  roundEvents,
  roundIndexAt,
  tickToSeconds,
  validateTenPlayers,
} from './selectors.ts';
import { sliceTracksByRange, visibleCoverRange } from './tracks.ts';
import type { Replay } from './types.ts';

function assert(condition: boolean, message: string): void {
  if (!condition) throw new Error(message);
}

function payload(): Record<string, unknown> {
  return JSON.parse(JSON.stringify(buildSampleReplay())) as Record<string, unknown>;
}

function expectReject(value: unknown, snippet: string): void {
  let message = '';
  try {
    parseReplayPayload(value);
  } catch (error) {
    message = error instanceof Error ? error.message : String(error);
  }
  assert(message !== '' && message.includes(snippet), `应拒绝「${snippet}」，实际：${message || '通过校验'}`);
}

// --- #42 parseReplayPayload ---

test('#42：events 缺失、null 或逐元素非法时拒绝', () => {
  const base = payload();
  expectReject({ ...base, events: undefined }, 'events');
  expectReject({ ...base, events: null }, 'events');
  expectReject({ ...base, events: 'nope' }, 'events');
  expectReject({ ...base, events: [null] }, '击杀事件不是对象');
  expectReject({ ...base, events: [...(base.events as unknown[]), { tick: NaN, killer: 1, victim: 6, headshot: true }] }, 'tick');
  expectReject({ ...base, events: [...(base.events as unknown[]), { tick: 10, killer: 0, victim: 6, headshot: true }] }, '槽位');
  expectReject({ ...base, events: [...(base.events as unknown[]), { tick: 10, killer: 1, victim: 11, headshot: true }] }, '槽位');
  expectReject({ ...base, events: [...(base.events as unknown[]), { tick: 10, killer: 1, victim: 6, headshot: 'yes' }] }, 'headshot');
});

test('#42：帧 tick 必须严格递增，帧与帧内字段齐全且槽位唯一', () => {
  const base = payload();
  const frames = base.frames as { tick: number; players: unknown[] }[];
  const outOfOrder = [...frames];
  const tmp = outOfOrder[1]!;
  outOfOrder[1] = outOfOrder[2]!;
  outOfOrder[2] = tmp;
  expectReject({ ...base, frames: outOfOrder }, '未严格递增');
  expectReject({ ...base, frames: [...frames, frames[0]] }, '未严格递增');
  expectReject({ ...base, frames: [null, ...frames] }, '帧不是对象');
  expectReject({ ...base, frames: [{ tick: 0, players: [] }, ...frames] }, '名选手');

  const badFrame = frames.map((frame) => ({ ...frame, players: [...frame.players] }));
  const firstPlayer = badFrame[0]!.players[0] as Record<string, unknown>;
  expectReject({ ...base, frames: [{ ...badFrame[0]!, players: [null, ...badFrame[0]!.players.slice(1)] }, ...badFrame.slice(1)] }, '帧内选手不是对象');
  expectReject({ ...base, frames: [{ ...badFrame[0]!, players: [{ ...firstPlayer, slot: 2 }, ...badFrame[0]!.players.slice(1)] }, ...badFrame.slice(1)] }, '帧内槽位重复');
  expectReject({ ...base, frames: [{ ...badFrame[0]!, players: [{ ...firstPlayer, dir: NaN }, ...badFrame[0]!.players.slice(1)] }, ...badFrame.slice(1)] }, 'dir');
  expectReject({ ...base, frames: [{ ...badFrame[0]!, players: [{ ...firstPlayer, hp: undefined }, ...badFrame[0]!.players.slice(1)] }, ...badFrame.slice(1)] }, 'hp');
  expectReject({ ...base, frames: [{ ...badFrame[0]!, players: [{ ...firstPlayer, alive: 1 }, ...badFrame[0]!.players.slice(1)] }, ...badFrame.slice(1)] }, 'alive');
  expectReject({ ...base, frames: [{ ...badFrame[0]!, players: [{ ...firstPlayer, x: 2 }, ...badFrame[0]!.players.slice(1)] }, ...badFrame.slice(1)] }, '坐标');
});

test('#42/#74：花名册必须 10 人且槽位连续 1..10、名字与阵营合法', () => {
  const base = payload();
  const players = base.players as Record<string, unknown>[];
  expectReject({ ...base, players: players.slice(0, 9) }, '10 人');
  expectReject({ ...base, players: players.map((p, i) => (i === 1 ? { ...players[0] } : p)) }, '重复');
  expectReject({ ...base, players: players.map((p, i) => (i === 0 ? { ...p, slot: 11 } : p)) }, '1..10');
  expectReject({ ...base, players: players.map((p, i) => (i === 0 ? { ...p, name: '' } : p)) }, '名字为空');
  expectReject({ ...base, players: players.map((p, i) => (i === 0 ? { ...p, team: 'spec' } : p)) }, '阵营非法');
});

test('#42/#84：tickRate 必须有限且不小于 1，rounds 自洽', () => {
  const base = payload();
  for (const tickRate of [0, -64, NaN, Infinity, 1e-320]) {
    expectReject({ ...base, tickRate }, 'tickRate');
  }
  expectReject({ ...base, rounds: [null] }, '回合不是对象');
  expectReject({ ...base, rounds: [{ index: 0, startTick: 100, endTick: 0, winner: null }] }, '起止 tick');
  expectReject({ ...base, rounds: [{ index: -1, startTick: 0, endTick: 1, winner: null }] }, 'index');
  expectReject({ ...base, rounds: [{ index: 0, startTick: 0, endTick: 1, winner: 'both' }] }, 'winner');
  expectReject(null, '不是对象');
});

// --- #43 roundIndexAt ---

test('#43：共享边界 tick 归属新回合', () => {
  const replay = buildSampleReplay();
  const shared: Replay = {
    ...replay,
    rounds: [
      { index: 0, startTick: 0, endTick: 5735, winner: 't' },
      { index: 1, startTick: 5735, endTick: 12000, winner: 'ct' },
    ],
  };
  assert(roundIndexAt(shared, 5734) === 0, '5734 应属于 R1');
  assert(roundIndexAt(shared, 5735) === 1, '共享边界 5735 应属于 R2');
  assert(roundIndexAt(shared, 12000) === 1, '末尾 tick 应属于最后一个回合');
  assert(roundIndexAt(shared, -10) === 0, '早于首回合应兜底首回合');
  assert(roundIndexAt(shared, NaN) === 0, '非有限 tick 应兜底首回合');

  // 非重叠 fixture 的边界语义不变
  assert(roundIndexAt(replay, 639) === 0, '639 应属于 R1');
  assert(roundIndexAt(replay, 640) === 1, '640 应属于 R2');
  assert(roundIndexAt(replay, 1919) === 2, '1919 应属于 R3');
});

// --- #53 listLibrary ---

test('#53：listLibrary 透传 .dem 条目，firstReplay 只选可用回放', () => {
  const demo: LibraryEntry = {
    path: 'D:/demos/a.dem', name: 'a.dem', kind: 'demo', map: null, rounds: null, ticks: null, bytes: 100,
  };
  const usable: LibraryEntry = {
    path: 'D:/demos/replay.json', name: 'replay.json', kind: 'replay', map: 'de_mirage', rounds: 3, ticks: 1918, bytes: 1000,
  };
  assert(!isUsableEntry(demo), '.dem 不应算可用回放');
  assert(isUsableEntry(usable), 'replay 应可用');
  assert(firstReplay([demo, usable])?.path === usable.path, 'firstReplay 应跳过 .dem');
  assert(firstReplay([demo]) === null, '只有 .dem 时 firstReplay 应返回 null');

  mock.module('@tauri-apps/api/core', () => ({
    invoke: async () => [demo, usable, { path: '', name: 'bad', kind: 'demo' }, null],
  }));
  const globals = globalThis as unknown as { window?: unknown };
  const originalWindow = globals.window;
  globals.window = { __TAURI_INTERNALS__: {} };
  try {
    return listLibrary().then((entries) => {
      assert(entries.length === 2, `应透传 demo 与 replay 两个条目，实际 ${entries.length}`);
      assert(entries[0]?.kind === 'demo', '第一条应为 .dem 待导出条目');
      assert(entries[1]?.kind === 'replay', '第二条应为可载入回放');
    }).finally(() => {
      globals.window = originalWindow;
    });
  } finally {
    globals.window = originalWindow;
  }
});

// --- #54 tickToSeconds ---

test('#54：tickToSeconds 使用全局单调时间基，不按回合归零', () => {
  const replay = buildSampleReplay();
  const before = tickToSeconds(replay, 639);
  const after = tickToSeconds(replay, 640);
  assert(Math.abs(before - 639 / 64) < 1e-9, `639 tick 应为 ${639 / 64}s，实际 ${before}`);
  assert(Math.abs(after - 640 / 64) < 1e-9, `640 tick 应为 ${640 / 64}s，实际 ${after}`);
  assert(after > before, '跨回合时秒数必须单调递增');

  const elapsed = roundEvents(replay, 700)[0]?.elapsed ?? -1;
  assert(Math.abs(elapsed - 200 / 64) < 1e-9, 'roundEvents.elapsed 仍应是回合内相对秒数');
});

// --- #79 heatGrid ---

test('#79：heatGrid 校验正整数尺寸并跳过非有限坐标', () => {
  const spot = { tick: 1, victim: 1, x: 0.5, y: 0.5 };
  const badSizes: [number, number][] = [
    [8, -1], [8, 0], [0, 8], [8, 0.5], [NaN, 8], [8, Infinity], [Number.MAX_SAFE_INTEGER, 2],
  ];
  for (const [cols, rows] of badSizes) {
    let threw = false;
    try {
      heatGrid([spot], cols, rows);
    } catch (error) {
      threw = error instanceof Error && !(error instanceof RangeError);
    }
    assert(threw, `尺寸 (${cols}, ${rows}) 应抛可读 Error 而非 RangeError 或静默截断`);
  }

  const cells = heatGrid(
    [spot, { tick: 2, victim: 2, x: NaN, y: 0.5 }, { tick: 3, victim: 3, x: 0.5, y: Infinity }, null as never],
    8,
    8,
  );
  assert(cells.length === 64, '应返回 8×8 网格');
  assert(cells.reduce((sum, cell) => sum + cell.count, 0) === 1, '非有限坐标应跳过，不产生字符串键');
  assert(cells.some((cell) => cell.count === 1 && cell.level === 1), '唯一有效落点应为最热格');
});

// --- #83 visibleCoverRange ---

test('#83：visibleCoverRange 用有限性守卫并夹取 scroll/overscan', () => {
  const badInputs: [number, number, number, number, number][] = [
    [NaN, 120, 240, 10, 1],
    [0, NaN, 240, 10, 1],
    [0, 120, NaN, 10, 1],
    [0, 120, 240, NaN, 1],
    [0, 120, 240, 10, NaN],
    [0, Infinity, 240, 10, 1],
    [Infinity, 120, 240, 10, 1],
  ];
  for (const args of badInputs) {
    const range = visibleCoverRange(...args);
    assert(range.start === 0 && range.end === -1, `非法输入应返回空区间，实际 ${JSON.stringify(range)}`);
    assert(sliceTracksByRange([{ slot: 1 }], range).length === 0, '空区间应切出 0 路');
  }

  const clamped = visibleCoverRange(-50, 120, 240, 10, -3);
  assert(Number.isInteger(clamped.start) && Number.isInteger(clamped.end), '区间下标应为整数');
  assert(clamped.start >= 0 && clamped.end <= 9 && clamped.start <= clamped.end, '区间应落在合法下标内');

  const far = visibleCoverRange(1e9, 120, 240, 10, 1e9);
  assert(far.start === 0 && far.end === 9, `超界滚动与 overscan 应夹取到 0..9，实际 ${JSON.stringify(far)}`);
});

// --- #84 formatSeconds / tickToSeconds / safeTickRate ---

test('#84：非有限秒数与极小 tickRate 不产生 NaNs / Infinitys', () => {
  assert(formatSeconds(NaN) === '0.0s', 'formatSeconds(NaN) 应为 0.0s');
  assert(formatSeconds(Infinity) === '0.0s', 'formatSeconds(Infinity) 应为 0.0s');
  assert(formatSeconds(-Infinity) === '0.0s', 'formatSeconds(-Infinity) 应为 0.0s');
  assert(formatSeconds(-5) === '0.0s', '负秒数应夹到 0.0s');
  assert(formatSeconds(12.36) === '12.4s', '正常秒数应保留 1 位小数');

  const replay = buildSampleReplay();
  const tiny: Replay = { ...replay, tickRate: 1e-320 };
  assert(tickToSeconds(tiny, 100) === 0, '极小 tickRate 应兜底 0');
  assert(tickToSeconds(replay, NaN) === 0, '非有限 tick 应兜底 0');
  for (const row of roundEvents(tiny, 700)) {
    assert(Number.isFinite(row.elapsed), '极小 tickRate 下 roundEvents.elapsed 仍应有限');
  }
});

// --- #74 validateTenPlayers ---

test('#74：validateTenPlayers 固定要求 1..10 十人且槽位唯一', () => {
  const replay = buildSampleReplay();
  assert(validateTenPlayers(replay, 200).ok, '完整十人应通过');

  const nine: Replay = {
    ...replay,
    players: replay.players.slice(0, 9),
    frames: replay.frames.map((frame) => ({
      ...frame,
      players: frame.players.filter((p) => p.slot !== 10),
    })),
  };
  const nineResult = validateTenPlayers(nine, 200);
  assert(!nineResult.ok && nineResult.missing.includes(10), '9 人花名册不可绕过');

  const dupFrame: Replay = {
    ...replay,
    frames: replay.frames.map((frame) => ({
      ...frame,
      players: frame.players.map((p, i) => (i === 0 ? { ...p, slot: 2 } : p)),
    })),
  };
  const dupResult = validateTenPlayers(dupFrame, 200);
  assert(!dupResult.ok && dupResult.missing.includes(1), '帧内槽位重复应判失败');
});

// --- #75 fixture 自洽性 ---

test('#75：合成样本击杀者对立阵营且存活、胜方与阵亡一致、朝向贴合裁剪后位移', () => {
  const replay = buildSampleReplay();
  const teamOf = new Map(replay.players.map((p) => [p.slot, p.team]));

  for (const event of replay.events) {
    const frame = frameAt(replay, event.tick);
    if (!frame) throw new Error(`事件 tick ${event.tick} 找不到帧`);
    const killer = frame.players.find((p) => p.slot === event.killer);
    const victim = frame.players.find((p) => p.slot === event.victim);
    assert(killer !== undefined && killer.alive, `tick ${event.tick} 击杀者 P${event.killer} 应存活`);
    assert(victim !== undefined && !victim.alive, `tick ${event.tick} 受害者 P${event.victim} 应阵亡`);
    assert(teamOf.get(event.killer) !== teamOf.get(event.victim), `tick ${event.tick} 不应同队误杀`);
  }

  for (const round of replay.rounds) {
    const endFrame = frameAt(replay, round.endTick);
    if (!endFrame || !round.winner) throw new Error('回合末尾帧或 winner 缺失');
    const alive = (side: 't' | 'ct') =>
      endFrame.players.filter((p) => p.alive && teamOf.get(p.slot) === side).length;
    const loser = round.winner === 't' ? 'ct' : 't';
    assert(alive(round.winner) > alive(loser), `R${round.index} 胜方 ${round.winner} 存活人数应多于败方`);
    assert(alive(loser) === 2, `R${round.index} 败方应阵亡 3 人、剩 2 人`);
  }

  let aligned = 0;
  let total = 0;
  for (let i = 0; i < replay.frames.length - 1; i += 1) {
    const a = replay.frames[i]!;
    const b = replay.frames[i + 1]!;
    if (a.tick !== b.tick - 2) continue;
    for (const player of a.players) {
      assert(Number.isFinite(player.dir), `tick ${a.tick} P${player.slot} dir 必须有限`);
      const next = b.players.find((p) => p.slot === player.slot);
      if (!next) continue;
      const dx = next.x - player.x;
      const dy = next.y - player.y;
      if (Math.hypot(dx, dy) < 1e-6) continue;
      const vec = directionVector(player.dir);
      total += 1;
      if (vec.dx * dx + vec.dy * -dy > 0) aligned += 1;
    }
  }
  assert(total > 0 && aligned / total > 0.95, `dir 应与裁剪后实际位移同向，实际 ${aligned}/${total}`);
});
