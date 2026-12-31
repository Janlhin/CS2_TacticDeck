/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/video/sequences/get-next-sequence-number.ts
 * 已剥离：无（本文件无宿主依赖）
 */
import type { Sequence } from '../types/sequence.ts';

export function getNextSequenceNumber(sequences: Sequence[]) {
  const numbers = sequences.map((sequence) => sequence.number);
  if (numbers.length === 0) {
    return 1;
  }

  const highestNumber = Math.max(...numbers);

  return highestNumber + 1;
}
