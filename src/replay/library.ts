/**
 * 本机 demo 库：从 Rust 侧取候选列表、读回放，并在浏览器预览时优雅降级。
 * 校验逻辑保持纯函数，方便 `bun run test:web` 直接测。
 */

import type { Replay } from './types.ts';

export type LibraryEntry = {
  path: string;
  name: string;
  kind: 'demo' | 'replay';
  map: string | null;
  rounds: number | null;
  ticks: number | null;
  bytes: number;
};

const SLOT_MIN = 1;
const SLOT_MAX = 10;
const PLAYER_COUNT = 10;
/** 真实 CS2 tickrate 为 64/128；过小的非有限倒数会导致秒数换算溢出 */
const MIN_TICK_RATE = 1;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isSlot(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= SLOT_MIN && value <= SLOT_MAX;
}

function isNonNegativeInteger(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function isLibraryEntry(value: unknown): value is LibraryEntry {
  if (!isRecord(value)) return false;
  return (
    typeof value.path === 'string' &&
    value.path !== '' &&
    typeof value.name === 'string' &&
    value.name !== '' &&
    (value.kind === 'demo' || value.kind === 'replay')
  );
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke: call } = await import('@tauri-apps/api/core');
  return await call<T>(command, args);
}

/** 拉取本机 demo 库；透传 `.dem`（待导出）与 replay 条目，仅过滤空路径/非法条目 */
export async function listLibrary(dir?: string): Promise<LibraryEntry[]> {
  if (!isTauriRuntime()) return [];
  const entries = await invoke<unknown[]>('list_replays', dir ? { dir } : {});
  return Array.isArray(entries) ? entries.filter(isLibraryEntry) : [];
}

/** 只保留能直接载入的回放；`.dem` 需要先导出成 replay.json */
export function isUsableEntry(entry: LibraryEntry): boolean {
  return entry.kind === 'replay' && entry.path !== '' && entry.name !== '';
}

/** 取第一条可载入的回放，供启动时自动落位 */
export function firstReplay(entries: LibraryEntry[]): LibraryEntry | null {
  return entries.find(isUsableEntry) ?? null;
}

export function entryLabel(entry: LibraryEntry): string {
  const parts = [entry.name];
  if (entry.map) parts.push(entry.map);
  if (entry.rounds !== null) parts.push(`R${entry.rounds}`);
  if (entry.bytes > 0) parts.push(formatBytes(entry.bytes));
  return parts.join(' · ');
}

export function formatBytes(bytes: number): string {
  const safe = Number.isFinite(bytes) ? Math.max(0, bytes) : 0;
  if (safe < 1024) return `${safe} B`;
  const kb = safe / 1024;
  if (kb < 1024) return `${kb.toFixed(0)} KB`;
  return `${(kb / 1024).toFixed(1)} MB`;
}

/** 读一份 replay.json 并校验字段 */
export async function readReplay(path: string): Promise<Replay> {
  if (!isTauriRuntime()) throw new Error('浏览器预览下没有 Rust 桥，读不到本机文件');
  const payload = await invoke<unknown>('load_replay', { path });
  return parseReplayPayload(payload);
}

/**
 * 把外部 JSON 严格校验成 `Replay`。
 * 挡住会让回放崩溃或错位的硬伤：缺 events、帧乱序/重复 tick、帧内字段缺失或槽位重复、
 * 非 10 人花名册、非法 tickRate 与击杀事件。
 */
export function parseReplayPayload(value: unknown): Replay {
  if (!isRecord(value)) throw new Error('回放不是对象');
  const { map, tickRate, frames, rounds, players, events } = value;
  if (typeof map !== 'string' || map === '') throw new Error('回放缺少地图名');
  if (typeof tickRate !== 'number' || !Number.isFinite(tickRate) || tickRate < MIN_TICK_RATE) {
    throw new Error('回放的 tickRate 不合法');
  }
  if (!Array.isArray(frames) || frames.length === 0) throw new Error('回放没有帧');
  if (!Array.isArray(rounds) || rounds.length === 0) throw new Error('回放没有回合');
  if (!Array.isArray(players) || players.length !== PLAYER_COUNT) {
    throw new Error(`回放选手必须是 ${PLAYER_COUNT} 人`);
  }
  if (!Array.isArray(events)) throw new Error('回放缺少 events 数组');

  // 花名册：10 人且槽位连续 1..10，名字非空、阵营合法
  const rosterSlots = new Set<number>();
  for (const [index, player] of players.entries()) {
    if (!isRecord(player)) throw new Error(`第 ${index + 1} 名选手不是对象`);
    if (!isSlot(player.slot)) throw new Error('选手槽位必须在 1..10');
    if (rosterSlots.has(player.slot)) throw new Error(`选手槽位重复：P${player.slot}`);
    rosterSlots.add(player.slot);
    if (typeof player.name !== 'string' || player.name === '') throw new Error(`P${player.slot} 名字为空`);
    if (player.team !== 't' && player.team !== 'ct') throw new Error(`P${player.slot} 阵营非法`);
  }
  for (let slot = SLOT_MIN; slot <= SLOT_MAX; slot += 1) {
    if (!rosterSlots.has(slot)) throw new Error(`回放缺少选手槽位：P${slot}`);
  }

  let maxObservedTick = 0;

  // 回合：起止 tick 必须为非负整数且自洽，否则时间轴、回合定位都会乱跳
  for (const round of rounds) {
    if (!isRecord(round)) throw new Error('回合不是对象');
    if (!isNonNegativeInteger(round.index)) throw new Error('回合 index 必须是非负整数');
    if (
      !isNonNegativeInteger(round.startTick) ||
      !isNonNegativeInteger(round.endTick) ||
      round.startTick > round.endTick
    ) {
      throw new Error(`回合 ${round.index} 的起止 tick 不合法`);
    }
    if (
      round.winner !== undefined &&
      round.winner !== null &&
      round.winner !== 't' &&
      round.winner !== 'ct'
    ) {
      throw new Error(`回合 ${round.index} 的 winner 不合法`);
    }
    maxObservedTick = Math.max(maxObservedTick, round.endTick);
  }

  // 帧与帧内玩家：tick 严格递增（供二分查找），坐标在 [0,1]，dir/hp/alive 齐全且槽位唯一
  let lastTick = -1;
  for (const frame of frames) {
    if (!isRecord(frame)) throw new Error('帧不是对象');
    if (!isNonNegativeInteger(frame.tick)) throw new Error('帧的 tick 必须是非负整数');
    if (frame.tick <= lastTick) throw new Error(`帧 tick 未严格递增：${frame.tick} <= ${lastTick}`);
    lastTick = frame.tick;
    maxObservedTick = Math.max(maxObservedTick, frame.tick);
    if (!Array.isArray(frame.players) || frame.players.length !== PLAYER_COUNT) {
      throw new Error(`tick ${frame.tick} 的帧必须含 ${PLAYER_COUNT} 名选手`);
    }
    const seen = new Set<number>();
    for (const playerFrame of frame.players) {
      if (!isRecord(playerFrame)) throw new Error(`tick ${frame.tick} 的帧内选手不是对象`);
      const slot = playerFrame.slot;
      if (!isSlot(slot)) throw new Error(`tick ${frame.tick} 帧内槽位不合法`);
      if (seen.has(slot)) throw new Error(`tick ${frame.tick} 帧内槽位重复：P${slot}`);
      seen.add(slot);
      const { x, y, dir, hp, alive } = playerFrame;
      if (
        typeof x !== 'number' ||
        typeof y !== 'number' ||
        !Number.isFinite(x) ||
        !Number.isFinite(y) ||
        x < 0 ||
        x > 1 ||
        y < 0 ||
        y > 1
      ) {
        throw new Error(`tick ${frame.tick} 帧内 P${slot} 坐标不是 [0,1] 内有限数`);
      }
      if (typeof dir !== 'number' || !Number.isFinite(dir)) {
        throw new Error(`tick ${frame.tick} 帧内 P${slot} 缺少有限 dir`);
      }
      if (typeof hp !== 'number' || !Number.isFinite(hp) || hp < 0) {
        throw new Error(`tick ${frame.tick} 帧内 P${slot} 缺少合法 hp`);
      }
      if (typeof alive !== 'boolean') {
        throw new Error(`tick ${frame.tick} 帧内 P${slot} 缺少布尔 alive`);
      }
    }
  }

  // 击杀事件：tick、双方槽位与 headshot 齐全，避免渲染期 TypeError
  for (const event of events) {
    if (!isRecord(event)) throw new Error('击杀事件不是对象');
    if (!isNonNegativeInteger(event.tick)) throw new Error('击杀事件 tick 必须是非负整数');
    if (!isSlot(event.killer) || !isSlot(event.victim)) throw new Error('击杀事件槽位必须在 1..10');
    if (typeof event.headshot !== 'boolean') throw new Error('击杀事件 headshot 必须是布尔值');
    maxObservedTick = Math.max(maxObservedTick, event.tick);
  }

  if (!Number.isFinite(maxObservedTick / tickRate)) {
    throw new Error('回放的 tickRate 过小，秒数换算溢出');
  }

  // 以上已逐字段校验，可直接作为 Replay 返回
  return value as Replay;
}
