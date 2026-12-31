/**
 * Copyright (c) 2026 CS2_TacticDeck contributors
 * 本仓库整体以 AGPL-3.0-or-later 分发（见 LICENSE / NOTICE）。
 * 来源：Informed by akiver/cs-demo-manager (MIT) @ b0d3258 —— 本文件为本地适配层，非上游文件的移植：
 *   取上游 src/node/settings/settings.ts（VideoSettings 子集）与 src/node/settings/default-settings.ts
 *   （默认值）的字段口径重组，未搬运上游 settings-store / Electron 持久化。
 *   批次 A 真正搬运文件的溯源见各文件头与 docs/csdm-reuse-plan.md。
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
