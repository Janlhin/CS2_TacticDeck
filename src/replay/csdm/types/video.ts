/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/types/video.ts
 * 已剥离：csdm/node/settings/settings 的 FfmpegSettings（降级为 Record<string, unknown>）；
 *   csdm/common/types/counter-strike 的 Game 枚举降级为 string；encoder-software / video-status 枚举
 *   本批次未单独搬运，分别降级为 string；../error-code 的 ErrorCode 枚举降级为 number。
 */
import type { Sequence } from './sequence.ts';
import type { RecordingOutput } from './recording-output.ts';
import type { RecordingSystem } from './recording-system.ts';

export type Video = {
  id: string;
  date: string;
  checksum: string;
  demoPath: string;
  mapName: string;
  game: string;
  tickrate: number;
  recordingSystem: RecordingSystem;
  recordingOutput: RecordingOutput;
  encoderSoftware: string;
  framerate: number;
  width: number;
  height: number;
  closeGameAfterRecording: boolean;
  keepRawFilesOnGameError: boolean;
  concatenateSequences: boolean;
  outputFileName: string;
  ffmpegSettings: Record<string, unknown>;
  outputFolderPath: string;
  sequences: Sequence[];
  output: string;
  status: string;
  trueView: boolean;
  errorCode?: number;
  currentSequence?: number;
  currentSequencePosition?: number;
};

export type AddVideoPayload = Omit<Video, 'id' | 'date' | 'status' | 'output'> & {
  id?: string;
  date?: string;
};

export type WatchVideoSequencesPayload = Omit<
  Video,
  'id' | 'date' | 'status' | 'output' | 'errorCode' | 'currentSequence' | 'currentSequencePosition'
>;
