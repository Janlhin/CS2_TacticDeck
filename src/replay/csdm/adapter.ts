/**
 * Copyright (c) 2026 CS2_TacticDeck contributors
 * 本仓库整体以 AGPL-3.0-or-later 分发（见 LICENSE / NOTICE）。
 * 来源：Informed by akiver/cs-demo-manager (MIT) @ b0d3258 —— 本文件为本地适配层，非上游文件的移植；
 *   仅参考其 Match / Kill / MatchPlayer 接口形状。批次 A 真正搬运文件的溯源见各文件头与
 *   docs/csdm-reuse-plan.md。
 * 已剥离：无外部宿主依赖；只读 `src/replay/types.ts` 的既有契约，不修改它。
 *
 * 注意（与待决项 Q-B 的关系）：我们的 `KillEvent.killer / victim` 是槽位号 slot（1..10），不是
 *   steamId。这里把 slot 映射成伪 steamId 字符串 `slot:<n>`，仅为让批次 A 的纯逻辑在内存里闭环；
 *   这是本地适配层的临时做法，**不代表 Q-B（直接采用 CSDM 模型形状 vs. 保留适配层）的裁决结论**。
 */
import type { Replay } from '../types.ts';
import type { Match, MatchRound, MatchTeam } from './types/match.ts';
import type { MatchPlayer } from './types/match-player.ts';
import type { Kill } from './types/kill.ts';

/** 把槽位号映射成本批次内部使用的伪 steamId（仅本地闭环用）。 */
export function slotSteamId(slot: number): string {
  return `slot:${slot}`;
}

/** 反向解析伪 steamId 对应的槽位号；解析失败返回 NaN。 */
export function steamIdToSlot(steamId: string): number {
  return Number(steamId.replace(/^slot:/, ''));
}

/**
 * kill 所在回合编号（C-06 显式语义，不再静默回退）：
 *  - tick 落在某个回合区间内（含端点）→ 该回合编号；
 *  - tick 落在所有回合之前（回合开始前 / 录像开头）→ 回 1；
 *  - 其余（回合之间的 gap、最后一回合之后）→ 回退到「最近的已结束回合」，即最后一个
 *    startTick ≤ tick 的回合。理由：事件序列按 roundNumber 过滤归属，把 gap 内的 kill
 *    归到回合 1 会把后段击杀错编进第一条序列；归到最近的已开始回合与 CS2 直播观感一致。
 */
function roundNumberAtTick(replay: Replay, tick: number): number {
  const exact = replay.rounds.find((item) => tick >= item.startTick && tick <= item.endTick);
  if (exact) return exact.index + 1;
  const started = replay.rounds.filter((item) => item.startTick <= tick);
  if (started.length === 0) return 1;
  const last = started[started.length - 1];
  return last ? last.index + 1 : 1;
}

function playerNameAtSlot(replay: Replay, slot: number): string {
  return replay.players.find((player) => player.slot === slot)?.name ?? '';
}

function playerTeamAtSlot(replay: Replay, slot: number): string {
  return replay.players.find((player) => player.slot === slot)?.team ?? '';
}

function toMatchPlayer(slot: number, name: string, team: string): MatchPlayer {
  return {
    steamId: slotSteamId(slot),
    name,
    killCount: 0,
    deathCount: 0,
    assistCount: 0,
    damageHealth: 0,
    damageArmor: 0,
    averageDamagePerRound: 0,
    averageKillsPerRound: 0,
    averageDeathsPerRound: 0,
    averageUtilityDamagePerRound: 0,
    headshotCount: 0,
    headshotPercentage: 0,
    mvpCount: 0,
    firstKillCount: 0,
    firstDeathCount: 0,
    rankType: '',
    rank: '',
    oldRank: '',
    winsCount: 0,
    vsOneCount: 0,
    vsTwoCount: 0,
    vsThreeCount: 0,
    vsFourCount: 0,
    vsFiveCount: 0,
    vsOneLostCount: 0,
    vsTwoLostCount: 0,
    vsThreeLostCount: 0,
    vsFourLostCount: 0,
    vsFiveLostCount: 0,
    vsOneWonCount: 0,
    vsTwoWonCount: 0,
    vsThreeWonCount: 0,
    vsFourWonCount: 0,
    vsFiveWonCount: 0,
    bombPlantedCount: 0,
    bombDefusedCount: 0,
    killDeathRatio: 0,
    score: 0,
    teamName: team,
    kast: 0,
    utilityDamage: 0,
    tradeKillCount: 0,
    tradeDeathCount: 0,
    firstTradeKillCount: 0,
    firstTradeDeathCount: 0,
    oneKillCount: 0,
    twoKillCount: 0,
    threeKillCount: 0,
    fourKillCount: 0,
    fiveKillCount: 0,
    collateralKillCount: 0,
    wallbangKillCount: 0,
    noScopeKillCount: 0,
    avatar: null,
    hostageRescuedCount: 0,
    hltvRating: 0,
    hltvRating2: 0,
    lastBanDate: null,
    crosshairShareCode: null,
    inspectWeaponCount: 0,
    deathWhileInspectingWeaponCount: 0,
    color: '',
    tagIds: [],
  };
}

function toMatchRounds(replay: Replay): MatchRound[] {
  return replay.rounds.map((round) => ({
    number: round.index + 1,
    // C-12：上游序列编排的 startTick = freezetimeEndTick - tickrate×before 不做钳制（忠实上游），
    // 钳制收敛在适配层入口：freezetimeEndTick / startTick 一律 ≥1，不让负 tick 进入编排器。
    startTick: Math.max(1, round.startTick),
    // 我们的契约没有单独的 freezetime 结束 tick，批次 A 用回合起点顶替；后续接真实 freezetime 时再调整。
    freezetimeEndTick: Math.max(1, round.startTick),
    endTick: round.endTick,
    winnerTeamName: '',
    // C-13：winnerSide 的语义是获胜方阵营（上游 TeamNumber：'CT'/'T'；本批次降级为 string）。
    // 我们的 Replay 侧 round.winner 的实际取值就是 TeamSide（'t'/'ct'），直接透传；
    // winnerTeamName 需要队名而 Replay 契约没有队名映射，不再误填 side，置空待 Q-B 裁决。
    winnerSide: round.winner ?? '',
  }));
}

function toKills(replay: Replay): Kill[] {
  return replay.events.map((event, index) => {
    const killerTeam = playerTeamAtSlot(replay, event.killer);
    const victimTeam = playerTeamAtSlot(replay, event.victim);
    return {
      id: `kill-${index}`,
      matchChecksum: '',
      tick: event.tick,
      roundNumber: roundNumberAtTick(replay, event.tick),
      killerSteamId: slotSteamId(event.killer),
      killerName: playerNameAtSlot(replay, event.killer),
      killerSide: killerTeam,
      // F-09（与 C-13 同型）：killerTeamName 需要队名而 Replay 契约没有队名映射
      // （PlayerMeta.team 只有 side），不再误填 side 值，置空待 Q-B 裁决。
      killerTeamName: '',
      killerX: 0,
      killerY: 0,
      killerZ: 0,
      isKillerAirborne: false,
      isKillerBlinded: false,
      victimSteamId: slotSteamId(event.victim),
      victimName: playerNameAtSlot(replay, event.victim),
      victimSide: victimTeam,
      victimTeamName: '', // F-09：同 killerTeamName，置空待 Q-B
      victimX: 0,
      victimY: 0,
      victimZ: 0,
      isVictimAirborne: false,
      isVictimBlinded: false,
      assisterSteamId: '',
      assisterName: '',
      assisterSide: '',
      assisterTeamName: '',
      assisterX: 0,
      assisterY: 0,
      assisterZ: 0,
      isHeadshot: event.headshot,
      penetratedObjects: 0,
      isAssistedFlash: false,
      isKillerControllingBot: false,
      isVictimControllingBot: false,
      isAssisterControllingBot: false,
      isTradeKill: false,
      isTradeDeath: false,
      isThroughSmoke: false,
      isNoScope: false,
      distance: 0,
      weaponName: '',
      weaponType: '',
    };
  });
}

function emptyTeam(): MatchTeam {
  return { name: '', currentSide: '', letter: '', score: 0 };
}

/** 把我们的 `Replay` 映射成批次 A 编排器需要的 `Match` 形状；未携带的字段填零值/空串。 */
export function replayToCsdmMatch(replay: Replay): Match {
  const lastRound = replay.rounds[replay.rounds.length - 1];
  const lastFrame = replay.frames[replay.frames.length - 1];
  const tickCount = lastRound?.endTick ?? lastFrame?.tick ?? 0;
  const players: MatchPlayer[] = replay.players.map((meta) =>
    toMatchPlayer(meta.slot, meta.name, meta.team),
  );

  return {
    checksum: '',
    demoFilePath: replay.meta?.source ?? '',
    game: 'cs2',
    name: replay.map,
    source: '',
    type: '',
    serverName: '',
    clientName: '',
    networkProtocol: 0,
    tickCount,
    tickrate: replay.tickRate,
    frameRate: 0,
    duration: 0,
    gameMode: '',
    isRanked: false,
    mapName: replay.map,
    killCount: replay.events.length,
    deathCount: replay.events.length,
    assistCount: 0,
    collateralKillCount: 0,
    shotCount: 0,
    players,
    rounds: toMatchRounds(replay),
    kills: toKills(replay),
    blinds: [],
    clutches: [],
    shots: [],
    bombsPlanted: [],
    bombsDefused: [],
    bombsExploded: [],
    chatMessages: [],
    playersEconomies: [],
    grenadeBuys: [],
    playerPositions: [],
    grenadePositions: [],
    chickenPositions: [],
    chickenDeaths: [],
    teamA: emptyTeam(),
    teamB: emptyTeam(),
    winnerName: '',
    winnerSide: '',
    maxRounds: replay.rounds.length,
    date: '',
    comment: '',
    analyzeDate: '',
    damages: [],
    tagIds: [],
    shareCode: '',
    hasVacLiveBan: false,
    teamsEconomyStats: [],
  };
}

/** 我们的选手槽位对应的伪 steamId 列表，供编排器 `steamIds` 入参使用。 */
export function replayPlayerSteamIds(replay: Replay): string[] {
  return replay.players.map((player) => slotSteamId(player.slot));
}
