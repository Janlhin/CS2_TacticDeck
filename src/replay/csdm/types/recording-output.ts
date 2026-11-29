/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/recording-output.ts
 * 已剥离：无（本文件无宿主依赖）
 */
export const RecordingOutput = {
  Images: 'images',
  ImagesAndVideo: 'images-and-video',
  Video: 'video',
} as const;

export type RecordingOutput = (typeof RecordingOutput)[keyof typeof RecordingOutput];

export function isValidRecordingOutput(value: string): value is RecordingOutput {
  return Object.values(RecordingOutput).includes(value as RecordingOutput);
}
