/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/sequence-player-options.ts
 * 已剥离：无（本文件无宿主依赖）
 */
export type SequencePlayerOptions = {
  // @platform win32 Requires HLAE
  playerName: string;
  steamId: string;
  // @platform win32 Requires HLAE
  showKill: boolean;
  // @platform win32 Requires HLAE
  highlightKill: boolean;
  isVoiceEnabled: boolean;
};
