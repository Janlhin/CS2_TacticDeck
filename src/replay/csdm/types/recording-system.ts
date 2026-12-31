/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/recording-system.ts
 * 已剥离：无（本文件无宿主依赖）
 */
export const RecordingSystem = {
  CounterStrike: 'CS',
  HLAE: 'HLAE',
} as const;

export type RecordingSystem = (typeof RecordingSystem)[keyof typeof RecordingSystem];

export function isValidRecordingSystem(value: string): value is RecordingSystem {
  return Object.values(RecordingSystem).includes(value as RecordingSystem);
}
