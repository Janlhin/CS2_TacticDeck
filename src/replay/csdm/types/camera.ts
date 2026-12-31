/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/camera.ts
 * 已剥离：csdm/common/types/counter-strike 的 Game 枚举，game 字段降级为 string。
 */
export type CameraCoordinates = {
  x: number;
  y: number;
  z: number;
  yaw: number;
  pitch: number;
};

export type Camera = CameraCoordinates & {
  id: string;
  name: string;
  game: string;
  mapName: string;
  comment: string;
  color: string;
  imagePath: string | null;
};
