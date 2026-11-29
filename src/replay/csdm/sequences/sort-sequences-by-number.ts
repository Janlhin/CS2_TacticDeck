/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/video/sequences/sort-sequences-by-number.ts
 * 已剥离：无。上游用 `Array.prototype.toSorted`，本仓库 lib 为 ES2022，改为等价的 `slice().sort()`，排序结果不变。
 */
import type { Sequence } from '../types/sequence.ts';

export function sortSequencesByNumber(sequences: Sequence[]) {
  return sequences.slice().sort((sequenceA, sequenceB) => sequenceA.number - sequenceB.number);
}
