/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：无独立对应文件；本文件是批次 A 在本仓库新增的本地适配层，把我们的 `Replay` 形状映射成
 *   CSDM 序列编排器需要的 `Match` / `Kill` / `MatchPlayer` 入参。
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

function roundNumberAtTick(replay: Replay, tick: number): number {
  const round = replay.rounds.find((item) => tick >= item.startTick && tick <= item.endTick);
  return round ? round.index + 1 : 1;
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
    startTick: round.startTick,
    // 我们的契约没有单独的 freezetime 结束 tick，批次 A 用回合起点顶替；后续接真实 freezetime 时再调整。
    freezetimeEndTick: round.startTick,
    endTick: round.endTick,
    winnerTeamName: round.winner ?? '',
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
      killerTeamName: killerTeam,
      killerX: 0,
      killerY: 0,
      killerZ: 0,
      isKillerAirborne: false,
      isKillerBlinded: false,
      victimSteamId: slotSteamId(event.victim),
      victimName: playerNameAtSlot(replay, event.victim),
      victimSide: victimTeam,
      victimTeamName: victimTeam,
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
