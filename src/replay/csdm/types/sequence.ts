/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/sequence.ts
 * 已剥离：无（仅保留本地类型互引）
 */
import type { SequencePlayerOptions } from './sequence-player-options.ts';
import type { PlayerCameraFocus } from './player-camera-focus.ts';
import type { CustomCameraFocus } from './custom-camera-focus.ts';

export type Sequence = {
  /**
   * The sequence number defines the order of the sequence in the final video, not during recording.
   * It means that a sequence can be recorded in any order, but it will be sorted by number when generating the final video.
   */
  number: number;
  startTick: number;
  endTick: number;
  showXRay: boolean;
  showAssists: boolean;
  showOnlyDeathNotices: boolean;
  playersOptions: SequencePlayerOptions[];
  playerCameras: PlayerCameraFocus[];
  cameras: CustomCameraFocus[];
  playerVoicesEnabled: boolean;
  recordAudio: boolean;
  // @platform win32 Requires HLAE
  deathNoticesDuration: number;
  cfg?: string;
};
