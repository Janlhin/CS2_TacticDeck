/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/node/settings/settings.ts（VideoSettings 子集）+ src/node/settings/default-settings.ts（默认值）
 * 已剥离：上游整个 settings-store / Electron 持久化与其余 VideoSettings 字段；批次 A 只保留编排器实际读取的
 *   6 个字段，默认值与上游 default-settings.video 块一致（showXRay / showAssists / showOnlyDeathNotices /
 *   playerVoicesEnabled / recordAudio 为 true，deathNoticesDuration 为 5）。
 */

/** 批次 A 序列编排实际用到的 VideoSettings 字段子集。 */
export type CsdmSequenceSettings = {
  showOnlyDeathNotices: boolean;
  deathNoticesDuration: number;
  showXRay: boolean;
  showAssists: boolean;
  recordAudio: boolean;
  playerVoicesEnabled: boolean;
};

/** 与上游 `defaultSettings.video` 对齐的内存默认值；不接持久化存储。 */
export const DEFAULT_CSDM_SEQUENCE_SETTINGS: CsdmSequenceSettings = {
  showOnlyDeathNotices: true,
  deathNoticesDuration: 5,
  showXRay: true,
  showAssists: true,
  recordAudio: true,
  playerVoicesEnabled: true,
};
