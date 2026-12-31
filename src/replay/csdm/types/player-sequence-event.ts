/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/player-sequence-event.ts
 * 已剥离：无（本文件无宿主依赖）
 */
export const PlayerSequenceEvent = {
  Kills: 'kills',
  Deaths: 'deaths',
  Rounds: 'rounds',
} as const;

export type PlayerSequenceEvent = (typeof PlayerSequenceEvent)[keyof typeof PlayerSequenceEvent];

export function isValidPlayerSequenceEvent(value: string): value is PlayerSequenceEvent {
  return Object.values(PlayerSequenceEvent).includes(value as PlayerSequenceEvent);
}
