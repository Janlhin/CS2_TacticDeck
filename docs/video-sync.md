# 视频 tick 同步层

本文件描述前端同步层 `src/replay/sync.ts` 的时间基、正反映射公式、seek 容差与依据、与 Rust 侧 `TickClock` 的职责边界，以及当前尚未接线的部分。该模块是纯逻辑：不读 DOM、不持有墙钟、不触发播放、不操作音频；对应单测在 `tests/sync.test.ts`。

## 时间基

全项目沿用单一时间基，不在视频模块另造第二套换算：

- 共享时间一律用整数 tick 对齐；`tickRate` 是服务器 tick 率，通常为 64 tick/s，口径与 `src/replay/types.ts`、`src/replay/tracks.ts` 同源。
- 换算关系：

  ```text
  tick = startTick + t_seconds × tickRate
  ```

- 时间粒度：@64 tick/s 时 `1 tick = 1000 / 64 ≈ 15.625 ms`；本层所有毫秒残差都按 `1000 / tickRate` 折算。

## 正反映射

### tick → 视频时间：`videoTimeFromTick(track, tick, tickRate)`

把共享时间基上的目标 tick 换算成该轨 `<video>` 的 `currentTime` 秒数：

```text
clampedTick = clamp(tick, startTick, endTick)
seconds     = (clampedTick - startTick) / tickRate
```

- 目标落在轨外时夹紧到端点，结果里用 `clamped` 标出是否被夹紧，调用方据此判断是否越界。
- 返回 `{ tick, seconds, clamped }`。

### 视频时间 → tick：`tickFromVideoTime(track, currentTimeSeconds, tickRate)`

视频元素只能给秒数，本函数四舍五入回整数 tick，并保留小数残差供漂移对账：

```text
rawTick      = startTick + currentTimeSeconds × tickRate
tick         = round(rawTick)
residualTicks = rawTick - tick
residualMs   = residualTicks × 1000 / tickRate
```

- 返回 `{ tick, rawTick, residualTicks, residualMs }`；残差绝对值 ≤ 0.5 tick。
- 负秒数、非法 `tickRate`、起止反序轨均抛错，不静默给默认值。

### 漂移计算：`computeDrift(replayTick, videoTick, tickRate)`

```text
driftTicks = replayTick - videoTick
driftMs    = driftTicks × 1000 / tickRate
```

- 正数表示视频落后于回放主时钟，负数表示超前。本函数只做减法与折算，不判断是否校正；校正决策见 `planSeek`。

## seek 规划：`planSeek(track, currentVideoTick, targetTick, tickRate, toleranceTicks)`

对比视频当前 tick 与主时钟目标 tick，决定要不要定位、定位到哪一秒：

- 容差内（`|driftTicks| ≤ toleranceTicks`）：`needsSeek = false`，目标秒数仍算出但不动视频元素。
- 超容差（`|driftTicks| > toleranceTicks`，严格大于）：`needsSeek = true`，目标秒数由 `videoTimeFromTick` 夹紧到轨端点。
- 目标在轨外：`inBounds = false`，仍给出端点位置，由上层决定是否切轨。
- `currentVideoTick` 由调用方把 `<video>.currentTime` 经 `tickFromVideoTime` 换算后传入；本模块不读 DOM。

返回 `{ needsSeek, outOfTolerance, targetTick, targetSeconds, inBounds, driftTicks, driftMs, toleranceTicks }`。

## 容差与依据

`DEFAULT_TOLERANCE_TICKS = 2`（tick）。

- @64 tick/s：1 tick ≈ 15.625 ms，2 tick ≈ 31.25 ms。
- 30 fps 一帧约 33.3 ms，2 tick 不到一帧；60 fps 一帧约 16.7 ms，2 tick 约合一帧半，都在观感盲区以内。
- 小于这个偏差属于帧内量化抖动，不值得打断播放去 seek；只有超出容差才定位。容差可由调用方按轨覆盖，但不得取负数。

取值理由：容差取 1 tick 会把 30 fps 下一帧内的正常抖动也判成需要 seek，打断感偏强；取 3 tick 约 46.9 ms，超过 30 fps 一帧，落后一帧以上仍不校正，观感上能察觉。2 tick 落在「单帧以内」的中间值，与帧间隔量级对齐。

## 实测误差（单测网格计算）

下表数值来自 `tests/sync.test.ts` 对帧时间网格的逐点计算（非硬编码通过值），轨区间 100..420 tick、@64 tick/s、时长 5 s：

| 场景 | 帧率 | 最大量化误差（tick） | 最大量化误差（ms） | 断言上限 |
|---|---|---|---|---|
| 帧网格量化误差 | 30 fps | 1.067 | 16.67 | ≤ 2 tick / ≤ 32 ms |
| 帧网格量化误差 | 60 fps | 0.533 | 8.33 | ≤ 1 tick |
| 往返映射 tick → 秒 → tick | 30 / 60 fps | 0 | 0 | ≤ 1 tick |

- 量化误差来自「回放 tick 时刻对齐到最近视频帧」的网格取整，不是换算公式本身的损失。
- 往返映射最大偏差为 0 tick：秒数由同一 `tickRate` 折回整数 tick，不存在二次取整累积。

## 与 Rust `TickClock` 的边界

Rust 侧 `crates/tacticdeck-sync/src/clock.rs` 的 `TickClock` 是主时钟：以墙钟为参照推进 tick、吸收渲染帧抖动、维护漂移预算（`DRIFT_BUDGET` 100 ms / 3 min），并给出补偿倍速建议（`rate_to_close`）。

分工如下：

| 职责 | 归属 | 说明 |
|---|---|---|
| 墙钟参照、播放推进、长期漂移吸收 | Rust `TickClock` | 主时钟按帧 delta 推进，超 1 tick 一次性对齐，小偏差每帧吃 5% |
| 单轨要不要 seek、定位到哪一秒 | 前端 `sync.ts` | `planSeek` 只给决策与目标秒数，不持墙钟 |
| 实际写入 `currentTime`、播放/暂停竞争处理 | 上层组件 / 播放器 | 把决策落到 DOM，`sync.ts` 不直接碰元素 |
| 多轨相对对齐、音画同步 | 均未实现 | 不在本轮范围 |

校正方向：前端从桥接层拿到主时钟 tick，喂给 `planSeek`；`sync.ts` 不反向回写 Rust 时钟。长期墙钟对齐与倍速补偿归 `TickClock`，单轨定位决策归本模块，两者不重复持有漂移预算。

## 当前未接线部分

- **播放中不反向跟随**：`VideoBar` 目前只在暂停态按共享 tick 定位主轨视频；播放中不写 `currentTime`，避免与原生播放竞争。
- **漂移自动校正循环未接入**：`computeDrift` / `planSeek` 已就绪，但尚未接进帧循环定时调用；也没有按漂移自动调节播放倍速。
- **音频轨未涉及**：本层只处理视频画面时间，音画同步不在本轮范围。
- **多 POV 对齐未做**：映射与规划都按单路轨计算，多路录像之间的相对时间对齐留待后续。

## 与代码的对应关系

| 概念 | 代码位置 |
|---|---|
| tick ↔ 秒映射 | `src/replay/sync.ts`：`videoTimeFromTick`、`tickFromVideoTime` |
| 漂移与 seek 规划 | `src/replay/sync.ts`：`computeDrift`、`planSeek`、`DEFAULT_TOLERANCE_TICKS` |
| 纯逻辑回归 | `tests/sync.test.ts` |
| Rust 主时钟边界 | `crates/tacticdeck-sync/src/clock.rs`：`TickClock` |

工程规范见 [engineering-standards.md](engineering-standards.md)，录像轨清单契约见 [video-track-manifest.md](video-track-manifest.md)。
