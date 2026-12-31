/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/kill.ts
 * 已剥离：csdm/common/types/counter-strike 的 TeamNumber / WeaponName / WeaponType 枚举，
 *   相关字段降级为 string；csdm/common/types/base-event 的字段（id / matchChecksum / tick / roundNumber）已内联。
 */
export type Kill = {
  id: string;
  matchChecksum: string;
  tick: number;
  roundNumber: number;
  killerSteamId: string;
  killerName: string;
  killerSide: string;
  killerTeamName: string;
  killerX: number;
  killerY: number;
  killerZ: number;
  isKillerAirborne: boolean;
  isKillerBlinded: boolean;
  victimSteamId: string;
  victimName: string;
  victimSide: string;
  victimTeamName: string;
  victimX: number;
  victimY: number;
  victimZ: number;
  isVictimAirborne: boolean;
  isVictimBlinded: boolean;
  assisterSteamId: string;
  assisterName: string;
  assisterSide: string;
  assisterTeamName: string;
  assisterX: number;
  assisterY: number;
  assisterZ: number;
  isHeadshot: boolean;
  penetratedObjects: number;
  isAssistedFlash: boolean;
  isKillerControllingBot: boolean;
  isVictimControllingBot: boolean;
  isAssisterControllingBot: boolean;
  isTradeKill: boolean;
  isTradeDeath: boolean;
  isThroughSmoke: boolean;
  isNoScope: boolean;
  distance: number;
  weaponName: string;
  weaponType: string;
};
