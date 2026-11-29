/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/video-container.ts
 * 已剥离：无（本文件无宿主依赖）
 */
export const VideoContainer = {
  AVI: 'avi',
  MP4: 'mp4',
  MKV: 'mkv',
  MOV: 'mov',
} as const;

export type VideoContainer = (typeof VideoContainer)[keyof typeof VideoContainer];

export function isValidVideoContainer(value: string): value is VideoContainer {
  return Object.values(VideoContainer).includes(value as VideoContainer);
}
