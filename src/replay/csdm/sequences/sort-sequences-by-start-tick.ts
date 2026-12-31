/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/video/sort-sequences-by-start-tick.ts
 * 已剥离：无。上游用 `Array.prototype.toSorted`，本仓库 lib 为 ES2022，改为等价的 `slice().sort()`，排序结果不变；
 *   起始 tick 相同时按序号升序，与上游比较器一致。
 */
import type { Sequence } from '../types/sequence.ts';

export function sortSequencesByStartTick(sequences: Sequence[]) {
  return sequences.slice().sort((currentSequence, nextSequence) => {
    if (currentSequence.startTick < nextSequence.startTick) {
      return -1;
    }

    if (currentSequence.startTick > nextSequence.startTick) {
      return 1;
    }

    return currentSequence.number - nextSequence.number;
  });
}
