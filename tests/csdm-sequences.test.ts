import { test } from 'bun:test';

import { buildSampleReplay } from '../src/replay/fixture.ts';
import type { Replay } from '../src/replay/types.ts';
import { DEFAULT_CSDM_SEQUENCE_SETTINGS, type CsdmSequenceSettings } from '../src/replay/csdm/settings.ts';
import { replayPlayerSteamIds, replayToCsdmMatch, slotSteamId, steamIdToSlot } from '../src/replay/csdm/adapter.ts';
import { buildPlayersEventSequences } from '../src/replay/csdm/sequences/build-players-event-sequences.ts';
import { buildPlayersRoundsSequences } from '../src/replay/csdm/sequences/build-players-rounds-sequences.ts';
import { sortSequencesByNumber } from '../src/replay/csdm/sequences/sort-sequences-by-number.ts';
import { sortSequencesByStartTick } from '../src/replay/csdm/sequences/sort-sequences-by-start-tick.ts';
import { getNextSequenceNumber } from '../src/replay/csdm/sequences/get-next-sequence-number.ts';
import { PlayerSequenceEvent } from '../src/replay/csdm/types/player-sequence-event.ts';
import { Perspective } from '../src/replay/csdm/types/perspective.ts';
import type { Kill } from '../src/replay/csdm/types/kill.ts';
import type { Match } from '../src/replay/csdm/types/match.ts';
import type { MatchPlayer } from '../src/replay/csdm/types/match-player.ts';
import type { Sequence } from '../src/replay/csdm/types/sequence.ts';

// 测试口径与上游用例一致：tickrate 取 10，秒↔tick 换算心算方便；before=5s、after=2s。
const TICKRATE = 10;
const BEFORE = 5;
const AFTER = 2;
const KILLER = 'slot:1';
const VICTIM = 'slot:2';

function makeKill(tick: number, over: Partial<Kill> = {}): Kill {
  return {
    tick,
    roundNumber: 1,
    killerSteamId: KILLER,
    victimSteamId: VICTIM,
    weaponName: '',
    ...over,
  } as Kill;
}

function makeMatch(kills: Kill[], players: MatchPlayer[] = [], rounds: Match['rounds'] = [], tickCount = 100_000): Match {
  return {
    tickrate: TICKRATE,
    tickCount,
    players,
    rounds,
    kills,
  } as Match;
}

/** 手工构造最小 Replay：供适配层 roundNumber / 钳制 / winnerSide 用例使用（rounds/events 由用例给定） */
function makeReplay(over: Partial<Replay> & Pick<Replay, 'rounds' | 'events'>): Replay {
  return {
    map: 'de_test',
    tickRate: 64,
    players: [
      { slot: 1, name: 'Killer', team: 'ct' },
      { slot: 2, name: 'Victim', team: 't' },
    ],
    frames: [{ tick: 2100, players: [] }],
    ...over,
  };
}

function eventSequences(match: Match, settings: CsdmSequenceSettings = DEFAULT_CSDM_SEQUENCE_SETTINGS) {  return buildPlayersEventSequences({
    event: PlayerSequenceEvent.Kills,
    match,
    steamIds: [KILLER],
    rounds: [],
    perspective: Perspective.Player,
    weapons: [],
    settings,
    startSecondsBeforeEvent: BEFORE,
    endSecondsAfterEvent: AFTER,
    firstSequenceNumber: 1,
  });
}

function assert(condition: boolean, message: string): void {
  if (!condition) throw new Error(message);
}

test('事件序列：单次击杀前后各留配置秒数，起止 tick 被钳制', () => {
  const match = makeMatch([makeKill(100)], [{ steamId: KILLER, name: 'Killer' } as MatchPlayer]);
  const sequences = eventSequences(match);

  assert(sequences.length === 1, `单次击杀应只出 1 条序列，实际 ${sequences.length}`);
  const sequence = sequences[0];
  if (!sequence) throw new Error('序列缺失');
  assert(sequence.number === 1, `序号应为 1，实际 ${sequence.number}`);
  // 100 - 5*10 = 50；100 + 2*10 = 120
  assert(sequence.startTick === 50, `startTick 应为 50，实际 ${sequence.startTick}`);
  assert(sequence.endTick === 120, `endTick 应为 120，实际 ${sequence.endTick}`);
});

test('事件序列：同 tick 的两次击杀合并为一条', () => {
  const match = makeMatch([makeKill(100), makeKill(100)], [{ steamId: KILLER, name: 'Killer' } as MatchPlayer]);
  const sequences = eventSequences(match);

  assert(sequences.length === 1, `同 tick 应合并为 1 条，实际 ${sequences.length}`);
  const sequence = sequences[0];
  if (!sequence) throw new Error('序列缺失');
  assert(sequence.startTick === 50, `startTick 应为 50，实际 ${sequence.startTick}`);
  assert(sequence.endTick === 120, `endTick 应为 120，实际 ${sequence.endTick}`);
  // 合并时在上一条序列的中点补一个机位
  assert(sequence.playerCameras.length === 2, `合并序列应有 2 个机位，实际 ${sequence.playerCameras.length}`);
});

test('事件序列：相隔 2 s 合并，相隔 30 s 各自成段（对照上游 2 s / 10 s 阈值）', () => {
  // 2 s = 20 tick：落在上游“相邻序列需间隔 2 s”的重叠合并区间内
  const closeMatch = makeMatch([makeKill(100), makeKill(120)], [
    { steamId: KILLER, name: 'Killer' } as MatchPlayer,
  ]);
  const closeSequences = eventSequences(closeMatch);
  assert(closeSequences.length === 1, `相隔 2 s 应合并为 1 条，实际 ${closeSequences.length}`);

  // 30 s = 300 tick：超出 10 s 延长窗口，也不满足 2 s 重叠条件，应分成两条
  const farMatch = makeMatch([makeKill(100), makeKill(400)], [
    { steamId: KILLER, name: 'Killer' } as MatchPlayer,
  ]);
  const farSequences = eventSequences(farMatch);
  assert(farSequences.length === 2, `相隔 30 s 应分成 2 条，实际 ${farSequences.length}`);
  const first = farSequences[0];
  const second = farSequences[1];
  if (!first || !second) throw new Error('序列缺失');
  assert(first.endTick === 120, `远距首条 endTick 不应被延长，实际 ${first.endTick}`);
  assert(second.startTick === 350, `远距次条 startTick 应为 350，实际 ${second.startTick}`);
});

test('事件序列：相隔 3 s 合并且末段被延长到下一击杀之后', () => {
  // 3 s = 30 tick：在 10 s 延长窗口内，首条 end 延长到下一击杀 + after；随后重叠判定合并
  const match = makeMatch([makeKill(100), makeKill(130)], [
    { steamId: KILLER, name: 'Killer' } as MatchPlayer,
  ]);
  const sequences = eventSequences(match);
  assert(sequences.length === 1, `相隔 3 s 应合并为 1 条，实际 ${sequences.length}`);
  const sequence = sequences[0];
  if (!sequence) throw new Error('序列缺失');
  // 130 + 2*10 = 150
  assert(sequence.endTick === 150, `合并后 endTick 应为 150，实际 ${sequence.endTick}`);
});

test('事件序列：deathNoticesDuration 与其余开关按设置透传', () => {
  const settings: CsdmSequenceSettings = {
    ...DEFAULT_CSDM_SEQUENCE_SETTINGS,
    deathNoticesDuration: 7,
    showXRay: false,
    showAssists: false,
    showOnlyDeathNotices: false,
    recordAudio: false,
  };
  const match = makeMatch([makeKill(100)], [{ steamId: KILLER, name: 'Killer' } as MatchPlayer]);
  const sequences = eventSequences(match, settings);
  const sequence = sequences[0];
  if (!sequence) throw new Error('序列缺失');
  assert(sequence.deathNoticesDuration === 7, `deathNoticesDuration 应为 7，实际 ${sequence.deathNoticesDuration}`);
  assert(sequence.showXRay === false, 'showXRay 应透传为 false');
  assert(sequence.showAssists === false, 'showAssists 应透传为 false');
  assert(sequence.showOnlyDeathNotices === false, 'showOnlyDeathNotices 应透传为 false');
  assert(sequence.recordAudio === false, 'recordAudio 应透传为 false');

  const defaultSequences = eventSequences(match);
  const defaultSequence = defaultSequences[0];
  if (!defaultSequence) throw new Error('序列缺失');
  assert(defaultSequence.deathNoticesDuration === 5, `默认 deathNoticesDuration 应为 5，实际 ${defaultSequence.deathNoticesDuration}`);
});

test('回合序列：每回合一条、序号连续、起止 tick 对齐回合与死亡时刻', () => {
  const rounds = [
    { number: 1, startTick: 0, freezetimeEndTick: 100, endTick: 1000, winnerTeamName: '', winnerSide: '' },
    { number: 2, startTick: 1000, freezetimeEndTick: 1200, endTick: 2000, winnerTeamName: '', winnerSide: '' },
  ];
  const kills = [makeKill(1500, { roundNumber: 2, victimSteamId: KILLER })];
  const match = makeMatch(kills, [{ steamId: KILLER, name: 'Player' } as MatchPlayer], rounds);

  const sequences = buildPlayersRoundsSequences({
    match,
    steamIds: [KILLER],
    rounds: [],
    startSecondsBeforeEvent: 2,
    endSecondsAfterEvent: 3,
    settings: DEFAULT_CSDM_SEQUENCE_SETTINGS,
    firstSequenceNumber: 1,
  });

  assert(sequences.length === 2, `两个回合应出 2 条，实际 ${sequences.length}`);
  const first = sequences[0];
  const second = sequences[1];
  if (!first || !second) throw new Error('序列缺失');
  assert(first.number === 1 && second.number === 2, '序号应从 1 连续递增');
  // 100 - 2*10 = 80；回合 1 未死亡 → 1000 + 3*10 = 1030
  assert(first.startTick === 80, `回合 1 startTick 应为 80，实际 ${first.startTick}`);
  assert(first.endTick === 1030, `回合 1 endTick 应为 1030，实际 ${first.endTick}`);
  // 1200 - 2*10 = 1180；回合 2 死于 1500 → 1500 + 3*10 = 1530
  assert(second.startTick === 1180, `回合 2 startTick 应为 1180，实际 ${second.startTick}`);
  assert(second.endTick === 1530, `回合 2 endTick 应为 1530，实际 ${second.endTick}`);
});

test('回合序列：按选中回合过滤', () => {
  const rounds = [
    { number: 1, startTick: 0, freezetimeEndTick: 100, endTick: 1000, winnerTeamName: '', winnerSide: '' },
    { number: 2, startTick: 1000, freezetimeEndTick: 1200, endTick: 2000, winnerTeamName: '', winnerSide: '' },
  ];
  const match = makeMatch([], [{ steamId: KILLER, name: 'Player' } as MatchPlayer], rounds);
  const sequences = buildPlayersRoundsSequences({
    match,
    steamIds: [KILLER],
    rounds: [2],
    startSecondsBeforeEvent: 2,
    endSecondsAfterEvent: 3,
    settings: DEFAULT_CSDM_SEQUENCE_SETTINGS,
    firstSequenceNumber: 1,
  });
  assert(sequences.length === 1, `只选回合 2 应出 1 条，实际 ${sequences.length}`);
  assert(sequences[0]?.startTick === 1180, `应落在回合 2，startTick 实际 ${sequences[0]?.startTick}`);
});

test('机位：首条机位按起始 tick 锁定目标；合并序列在两击杀中点补机位', () => {
  const match = makeMatch([makeKill(100), makeKill(130)], [
    { steamId: KILLER, name: 'Killer' } as MatchPlayer,
  ]);
  const sequences = eventSequences(match);
  const sequence = sequences[0];
  if (!sequence) throw new Error('序列缺失');
  const [firstCamera, midCamera] = sequence.playerCameras;
  if (!firstCamera || !midCamera) throw new Error('机位缺失');
  assert(firstCamera.tick === sequence.startTick, '首个机位 tick 应等于序列起始 tick');
  assert(firstCamera.playerSteamId === KILLER, '首个机位应锁定击杀者');
  // 中点 = round((100 + 130) / 2) = 115
  assert(midCamera.tick === 115, `中点机位 tick 应为 115，实际 ${midCamera.tick}`);
  const ticks = sequence.playerCameras.map((camera) => camera.tick);
  const sorted = [...ticks].sort((a, b) => a - b);
  assert(JSON.stringify(ticks) === JSON.stringify(sorted), '机位 tick 应按时间升序');
});

test('排序：按起始 tick 排序，同 tick 按序号；按序号排序', () => {
  const byStart = sortSequencesByStartTick([
    { number: 1, startTick: 300 },
    { number: 2, startTick: 100 },
    { number: 3, startTick: 200 },
  ] as Sequence[]);
  assert(JSON.stringify(byStart.map((item) => item.number)) === '[2,3,1]', 'startTick 排序结果应为 [2,3,1]');

  const tied = sortSequencesByStartTick([
    { number: 3, startTick: 100 },
    { number: 1, startTick: 100 },
    { number: 2, startTick: 50 },
  ] as Sequence[]);
  assert(JSON.stringify(tied.map((item) => item.number)) === '[2,1,3]', '同 tick 应按序号排，结果应为 [2,1,3]');

  const byNumber = sortSequencesByNumber([
    { number: 3 },
    { number: 1 },
    { number: 2 },
  ] as Sequence[]);
  assert(JSON.stringify(byNumber.map((item) => item.number)) === '[1,2,3]', '序号排序结果应为 [1,2,3]');
});

test('编号：空列表返回 1；取最大序号 +1；重复序号不影响最大值口径', () => {
  assert(getNextSequenceNumber([]) === 1, '空列表下一个序号应为 1');
  assert(getNextSequenceNumber([{ number: 1 }, { number: 4 }, { number: 2 }] as Sequence[]) === 5, '最大 4 → 5');
  assert(getNextSequenceNumber([{ number: 3 }, { number: 3 }] as Sequence[]) === 4, '重复 3 → 4');
  assert(getNextSequenceNumber([{ number: 1 }, { number: 3 }] as Sequence[]) === 4, '跳号 1、3 → 4（max+1）');
});

test('适配层：样本 Replay 映射后编排不崩，序列数量合理、序号连续', () => {
  const replay = buildSampleReplay();
  const match = replayToCsdmMatch(replay);

  assert(match.tickrate === replay.tickRate, 'tickrate 应原样透传');
  assert(match.players.length === 10, `应映射 10 名选手，实际 ${match.players.length}`);
  assert(match.rounds.length === replay.rounds.length, '回合数应一致');
  assert(match.kills.length === replay.events.length, '击杀数应一致');

  const steamIds = replayPlayerSteamIds(replay);
  assert(steamIds.length === 10, '应给出 10 个伪 steamId');

  const eventSequencesList = buildPlayersEventSequences({
    event: PlayerSequenceEvent.Kills,
    match,
    steamIds,
    rounds: [],
    perspective: Perspective.Player,
    weapons: [],
    settings: DEFAULT_CSDM_SEQUENCE_SETTINGS,
    startSecondsBeforeEvent: 5,
    endSecondsAfterEvent: 2,
    firstSequenceNumber: 1,
  });
  assert(eventSequencesList.length > 0, '样本回放应至少产出 1 条事件序列');
  eventSequencesList.forEach((sequence, index) => {
    assert(sequence.number === index + 1, `第 ${index + 1} 条序号应连续`);
    assert(sequence.startTick >= 1, 'startTick 不应小于 1');
    assert(sequence.endTick >= sequence.startTick, 'endTick 不应早于 startTick');
  });

  const roundSequences = buildPlayersRoundsSequences({
    match,
    steamIds,
    rounds: [],
    startSecondsBeforeEvent: 2,
    endSecondsAfterEvent: 3,
    settings: DEFAULT_CSDM_SEQUENCE_SETTINGS,
    firstSequenceNumber: 1,
  });
  // 10 名选手 × 3 回合
  assert(roundSequences.length === 30, `回合序列应为 10×3=30 条，实际 ${roundSequences.length}`);
  roundSequences.forEach((sequence, index) => {
    assert(sequence.number === index + 1, `回合序列第 ${index + 1} 条序号应连续`);
  });
});

test('事件序列：小 tickCount 真正触发 start 钳 ≥1 与 end 钳 ≤tickCount（C-08）', () => {
  const match = makeMatch([makeKill(3)], [{ steamId: KILLER, name: 'Killer' } as MatchPlayer], [], 5);
  const sequences = eventSequences(match);
  assert(sequences.length === 1, `应出 1 条序列，实际 ${sequences.length}`);
  const sequence = sequences[0];
  if (!sequence) throw new Error('序列缺失');
  // 3 - 5*10 = -47 → 钳到 1；3 + 2*10 = 23 → 钳到 tickCount 5
  assert(sequence.startTick === 1, `startTick 应钳到 1，实际 ${sequence.startTick}`);
  assert(sequence.endTick === 5, `endTick 应钳到 tickCount 5，实际 ${sequence.endTick}`);
});

test('适配层：回合外 kill 的 roundNumber 显式回退到最近已结束回合，不静默归回合 1（C-06）', () => {
  const replay: Replay = makeReplay({
    rounds: [
      { index: 0, startTick: 100, endTick: 1000, winner: 'ct' },
      { index: 1, startTick: 1100, endTick: 2000, winner: 't' },
    ],
    events: [
      { tick: 50, killer: 1, victim: 2, headshot: false }, // 录像开头（所有回合之前）→ 1
      { tick: 1050, killer: 1, victim: 2, headshot: false }, // 回合间 gap（freezetime 区间同型）→ 最近已结束 = 1
      { tick: 1500, killer: 1, victim: 2, headshot: false }, // 回合 2 区间内 → 2
      { tick: 2050, killer: 1, victim: 2, headshot: false }, // 最后一回合之后 → 最近已结束 = 2（旧行为误回 1）
    ],
  });
  const match = replayToCsdmMatch(replay);
  const numbers = match.kills.map((kill) => kill.roundNumber);
  assert(JSON.stringify(numbers) === '[1,1,2,2]', `roundNumber 应为 [1,1,2,2]，实际 ${JSON.stringify(numbers)}`);
});

test('适配层：回合 startTick/freezetimeEndTick 钳 ≥1；winnerSide 为 side、winnerTeamName 不再误填（C-12/C-13）', () => {
  const replay: Replay = makeReplay({
    rounds: [
      { index: 0, startTick: 0, endTick: 640, winner: 'ct' },
      { index: 1, startTick: 700, endTick: 1340, winner: 't' },
    ],
    events: [],
  });
  const match = replayToCsdmMatch(replay);
  const first = match.rounds[0];
  if (!first) throw new Error('回合缺失');
  assert(first.startTick === 1, `startTick 应钳到 1，实际 ${first.startTick}`);
  assert(first.freezetimeEndTick === 1, `freezetimeEndTick 应钳到 1，实际 ${first.freezetimeEndTick}`);
  assert(first.winnerSide === 'ct', `winnerSide 应为 side 'ct'，实际 ${first.winnerSide}`);
  assert(first.winnerTeamName === '', `winnerTeamName 不应误填 side，实际 ${first.winnerTeamName}`);
  const second = match.rounds[1];
  if (!second) throw new Error('回合缺失');
  assert(second.startTick === 700, `正常起点的回合不应被钳制，实际 ${second.startTick}`);
  assert(second.winnerSide === 't', `winnerSide 应为 side 't'，实际 ${second.winnerSide}`);
});

test('适配层：kill 的 killer/victimTeamName 不再误填 side，置空待 Q-B（F-09，与 C-13 同型）', () => {
  const replay: Replay = makeReplay({
    rounds: [{ index: 0, startTick: 0, endTick: 640, winner: 'ct' }],
    events: [{ tick: 100, killer: 1, victim: 2, headshot: false }],
  });
  const match = replayToCsdmMatch(replay);
  const kill = match.kills[0];
  if (!kill) throw new Error('击杀缺失');
  assert(kill.killerSide === 'ct', `killerSide 应为 side 'ct'，实际 ${kill.killerSide}`);
  assert(kill.victimSide === 't', `victimSide 应为 side 't'，实际 ${kill.victimSide}`);
  assert(kill.killerTeamName === '', `killerTeamName 不应误填 side，实际 ${kill.killerTeamName}`);
  assert(kill.victimTeamName === '', `victimTeamName 不应误填 side，实际 ${kill.victimTeamName}`);
});

test('适配层：slot ↔ 伪 steamId 双向映射闭环', () => {
  for (const slot of [1, 5, 10]) {
    const steamId = slotSteamId(slot);
    assert(steamId === `slot:${slot}`, `伪 steamId 应为 slot:${slot}，实际 ${steamId}`);
    assert(steamIdToSlot(steamId) === slot, `反向解析应回到 ${slot}`);
  }
});
