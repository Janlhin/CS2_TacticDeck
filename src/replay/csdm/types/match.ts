/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/match.ts
 * 已剥离：team / chat-message / damage / shot / player-blind / clutch / bomb-planted / bomb-defused /
 *   player-position / grenade-position / chicken-death / chicken-position / bomb-exploded /
 *   player-economy / team-economy-stats / grenade-buy 等配套类型本批次未搬运，对应元素数组降级为
 *   `Record<string, unknown>[]` 占位；counter-strike 的 Game / DemoSource / DemoType / GameMode /
 *   TeamNumber 枚举降级为 string。MatchPlayer / Kill 保留本地移植版；Round 只内联编排器用到的字段。
 */
import type { MatchPlayer } from './match-player.ts';
import type { Kill } from './kill.ts';

/** 上游 Round 的批次 A 子集：序列编排只读 number / freezetimeEndTick / endTick。 */
export type MatchRound = {
  number: number;
  startTick: number;
  freezetimeEndTick: number;
  endTick: number;
  winnerTeamName: string;
  winnerSide: string;
};

/** 上游 Team 的批次 A 子集。 */
export type MatchTeam = {
  name: string;
  currentSide: string;
  letter: string;
  score: number;
};

/** 未搬运配套类型的元素占位，结构以后续批次或 Q-B 裁决为准。 */
type UnportedElement = Record<string, unknown>;

export type Match = {
  checksum: string;
  demoFilePath: string;
  game: string;
  name: string;
  source: string;
  type: string;
  serverName: string;
  clientName: string;
  networkProtocol: number;
  tickCount: number;
  tickrate: number;
  frameRate: number;
  duration: number;
  gameMode: string;
  isRanked: boolean;
  mapName: string;
  killCount: number;
  deathCount: number;
  assistCount: number;
  collateralKillCount: number;
  shotCount: number;
  players: MatchPlayer[];
  rounds: MatchRound[];
  kills: Kill[];
  blinds: UnportedElement[];
  clutches: UnportedElement[];
  shots: UnportedElement[];
  bombsPlanted: UnportedElement[];
  bombsDefused: UnportedElement[];
  bombsExploded: UnportedElement[];
  chatMessages: UnportedElement[];
  playersEconomies: UnportedElement[];
  grenadeBuys: UnportedElement[];
  playerPositions: UnportedElement[];
  grenadePositions: UnportedElement[];
  chickenPositions: UnportedElement[];
  chickenDeaths: UnportedElement[];
  teamA: MatchTeam;
  teamB: MatchTeam;
  winnerName: string;
  winnerSide: string;
  maxRounds: number;
  date: string;
  comment: string;
  analyzeDate: string;
  damages: UnportedElement[];
  tagIds: string[];
  shareCode: string;
  hasVacLiveBan: boolean;
  teamsEconomyStats: UnportedElement[];
};
