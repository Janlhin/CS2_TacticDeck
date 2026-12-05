/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/match-player.ts
 * 已剥离：csdm/common/types/counter-strike 的 Rank / RankType / PlayerColor 枚举，相关字段降级为 string。
 */
export type MatchPlayer = {
  steamId: string;
  name: string;
  killCount: number;
  deathCount: number;
  assistCount: number;
  damageHealth: number;
  damageArmor: number;
  averageDamagePerRound: number;
  averageKillsPerRound: number;
  averageDeathsPerRound: number;
  averageUtilityDamagePerRound: number;
  headshotCount: number;
  headshotPercentage: number;
  mvpCount: number;
  firstKillCount: number;
  firstDeathCount: number;
  rankType: string;
  rank: string;
  oldRank: string;
  winsCount: number;
  vsOneCount: number;
  vsTwoCount: number;
  vsThreeCount: number;
  vsFourCount: number;
  vsFiveCount: number;
  vsOneLostCount: number;
  vsTwoLostCount: number;
  vsThreeLostCount: number;
  vsFourLostCount: number;
  vsFiveLostCount: number;
  vsOneWonCount: number;
  vsTwoWonCount: number;
  vsThreeWonCount: number;
  vsFourWonCount: number;
  vsFiveWonCount: number;
  bombPlantedCount: number;
  bombDefusedCount: number;
  killDeathRatio: number;
  score: number;
  teamName: string;
  kast: number;
  utilityDamage: number;
  tradeKillCount: number;
  tradeDeathCount: number;
  firstTradeKillCount: number;
  firstTradeDeathCount: number;
  oneKillCount: number;
  twoKillCount: number;
  threeKillCount: number;
  fourKillCount: number;
  fiveKillCount: number;
  collateralKillCount: number;
  wallbangKillCount: number;
  noScopeKillCount: number;
  avatar: string | null;
  hostageRescuedCount: number;
  hltvRating: number;
  hltvRating2: number;
  lastBanDate: string | null;
  crosshairShareCode: string | null;
  inspectWeaponCount: number;
  deathWhileInspectingWeaponCount: number;
  color: string;
  tagIds: string[];
};
