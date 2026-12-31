/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/perspective.ts
 * 已剥离：无（本文件无宿主依赖）
 */
export const Perspective = {
  Player: 'player',
  Enemy: 'enemy',
} as const;

export type Perspective = (typeof Perspective)[keyof typeof Perspective];

export function isValidPerspective(value: string): value is Perspective {
  return Object.values(Perspective).includes(value as Perspective);
}
