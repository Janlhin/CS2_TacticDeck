# CSDM 代码复用清单

本文件回答一个问题：**从 `cs-demo-manager` 拿什么、怎么拿、拿回来要改哪里**。本批次（批次 A）已按锁定提交实测清点并落地纯逻辑模块；数字均可由 `../scripts/csdm-inventory.ps1` 复核。

| 项 | 值 |
|---|---|
| 上游 | <https://github.com/akiver/cs-demo-manager> |
| 许可证 | MIT（可商用、可修改、可再分发；义务是保留版权声明与许可全文） |
| 锁定快照 | `b0d3258cfdb435eb6707ed8fee771774c450aa11`（2026-11-16，短号 `b0d3258c`） |
| 本地参考克隆 | 仓库外只读参考，本机路径不入库（按上游 URL 与锁定 sha 重新浅克隆即可，见第 2 节） |
| 核对方式 | 参考克隆 `git rev-parse HEAD` 必须等于上表 sha；`scripts/csdm-inventory.ps1` 退出码 0 |
| 登记日期 | 2026-11-18 |
| 当前状态 | **批次 A 已搬运**（20 个一一对应文件 + 2 个本地新增文件）；批次 B / C 未搬运 |

一句话：**能搬、值得搬的是纯编排逻辑；2D 板面与热图留待后续批次；游戏内插件与 Electron 主进程不搬。**

## 1. MIT 义务与履行情况

上游 `LICENSE` 原文：`Copyright (c) 2014-present AkiVer`，MIT 许可。

- **版权头**：每个搬来的文件顶部为两行——上游版权行 `Copyright (c) 2014-present AkiVer`，加溯源行 `Adapted from akiver/cs-demo-manager (MIT) @ b0d3258`；同时注明上游路径与「已剥离」的宿主依赖。
- **许可全文**：上游 MIT 全文逐字存于 `docs/licenses/csdm-MIT.txt`（从参考克隆 `LICENSE` 原样复制，字节一致）；`third-party-notices.md` 第 1 节已登记 `cs-demo-manager` 为 MIT，并指向该全文。`NOTICE` 未改动。
- **人格与商标**：不改上游版权人姓名；不用其名做产品或商标；不搬上游视觉资产（图标、图片、雷达素材）。
- **溯源**：本清单第 3 节逐文件给出「本仓库路径 ↔ 上游路径」与行数，便于回溯与升级比对。

## 2. 取源码方式（可复核）

参考克隆在仓库外，步骤如下（全部为只读/克隆操作，不涉及本仓库提交）：

```powershell
git -c http.version=HTTP/1.1 clone --filter=blob:none --no-checkout `
  https://github.com/akiver/cs-demo-manager.git D:\Projects\_tmp\csdm-ref
cd D:\Projects\_tmp\csdm-ref
git -c http.version=HTTP/1.1 fetch --depth 1 origin b0d3258cfdb435eb6707ed8fee771774c450aa11
git checkout -q FETCH_HEAD
git rev-parse HEAD   # 必须输出 b0d3258cfdb435eb6707ed8fee771774c450aa11
```

## 3. 批次 A：序列编排（纯函数，已搬运）

落点 `../src/replay/csdm/`。行为对照上游 `src/common/video/sequences/` 与 `src/common/types/`；时间基仍是 tick × `match.tickrate`，不做秒/tick 换算。

### 3.1 一一对应移植清单

行数口径：`(Get-Content -LiteralPath <file>).Count`，与 `scripts/csdm-inventory.ps1` 一致。

| 本仓库路径 | 上游路径 | 本仓行数 | 上游行数 |
|---|---|---:|---:|
| `../src/replay/csdm/types/sequence.ts` | `src/common/types/sequence.ts` | 30 | 24 |
| `../src/replay/csdm/types/sequence-player-options.ts` | `src/common/types/sequence-player-options.ts` | 16 | 10 |
| `../src/replay/csdm/types/player-sequence-event.ts` | `src/common/types/player-sequence-event.ts` | 17 | 11 |
| `../src/replay/csdm/types/perspective.ts` | `src/common/types/perspective.ts` | 16 | 10 |
| `../src/replay/csdm/types/kill.ts` | `src/common/types/kill.ts` | 51 | 43 |
| `../src/replay/csdm/types/match.ts` | `src/common/types/match.ts` | 86 | 73 |
| `../src/replay/csdm/types/match-player.ts` | `src/common/types/match-player.ts` | 72 | 68 |
| `../src/replay/csdm/types/video.ts` | `src/common/types/video.ts` | 50 | 47 |
| `../src/replay/csdm/types/video-container.ts` | `src/common/types/video-container.ts` | 18 | 12 |
| `../src/replay/csdm/types/camera.ts` | `src/common/types/camera.ts` | 23 | 19 |
| `../src/replay/csdm/types/custom-camera-focus.ts` | `src/common/types/custom-camera-focus.ts` | 12 | 6 |
| `../src/replay/csdm/types/player-camera-focus.ts` | `src/common/types/player-camera-focus.ts` | 11 | 5 |
| `../src/replay/csdm/types/recording-system.ts` | `src/common/types/recording-system.ts` | 16 | 10 |
| `../src/replay/csdm/types/recording-output.ts` | `src/common/types/recording-output.ts` | 17 | 11 |
| `../src/replay/csdm/sequences/build-players-event-sequences.ts` | `src/common/video/sequences/build-players-event-sequences.ts` | 160 | 147 |
| `../src/replay/csdm/sequences/build-players-rounds-sequences.ts` | `src/common/video/sequences/build-players-rounds-sequences.ts` | 81 | 77 |
| `../src/replay/csdm/sequences/build-players-options.ts` | `src/common/video/sequences/build-players-options.ts` | 44 | 38 |
| `../src/replay/csdm/sequences/sort-sequences-by-start-tick.ts` | `src/common/video/sort-sequences-by-start-tick.ts` | 22 | 15 |
| `../src/replay/csdm/sequences/sort-sequences-by-number.ts` | `src/common/video/sequences/sort-sequences-by-number.ts` | 11 | 5 |
| `../src/replay/csdm/sequences/get-next-sequence-number.ts` | `src/common/video/sequences/get-next-sequence-number.ts` | 18 | 12 |

### 3.2 本地新增（上游无一一对应文件）

| 本仓库路径 | 行数 | 说明 |
|---|---:|---|
| `../src/replay/csdm/settings.ts` | 28 | 上游 `VideoSettings` 的 6 字段子集 + `default-settings.video` 默认值；不接持久化存储 |
| `../src/replay/csdm/adapter.ts` | 242 | 本地适配层：把我们的 `Replay` 映射成编排器需要的 `Match` / `Kill` / `MatchPlayer` 入参 |

### 3.3 移植时的改动点

1. **导入路径**：`csdm/common/...` 别名成本地相对路径；类型互引保留 `.ts` 扩展名，与本仓库既有风格一致。
2. **设置类型**：上游 `VideoSettings`（来自 `csdm/node/settings/settings`）替换为本地 `CsdmSequenceSettings`，只保留编排器实际读取的 6 个字段：`showOnlyDeathNotices` / `deathNoticesDuration` / `showXRay` / `showAssists` / `recordAudio` / `playerVoicesEnabled`。
3. **枚举降级**：`counter-strike` 系列枚举（`TeamNumber` / `WeaponName` / `WeaponType` / `Rank` / `RankType` / `PlayerColor` / `Game` / `DemoSource` / `DemoType` / `GameMode` 等）本批次未搬运，相关字段降级为 `string` / `number`；未搬运的配套事件数组在 `match.ts` 中占位为 `Record<string, unknown>[]`。
4. **辅助函数内联**：上游 `csdm/common/array/last-array-item` 在事件序列文件内联等价实现。
5. **排序 API**：上游用 `Array.prototype.toSorted`（ES2023），本仓库 lib 为 ES2022，改为等价的 `slice().sort()`，比较器与结果不变。
6. **时间基**：仍用 tick 与 `tickrate`；秒↔tick 换算沿用上游 `Math.round(tickrate * seconds)` 口径。

### 3.4 行为口径（与上游实现一致）

- 事件序列：击杀前后各留配置秒数；`startTick` 钳制到 ≥ 1，`endTick` 钳制到 ≤ `tickCount`。
- 合并阈值（上游局部常量，未改）：相邻序列间隔不足 **2 秒** 则并入上一条；下一击杀落在 **10 秒** 窗口内则把当前段末尾延长到下一击杀之后。同 tick 事件必然合并；中点补机位。
- 回合序列：每名选手 × 每回合一条；选手本回合死亡则止于死亡 tick，否则止于回合结束 tick。
- 机位：`playerCameras` 按 tick 排列；首条锁定当前事件目标，合并段在两击杀中点补一条。

### 3.5 测试

`../tests/csdm-sequences.test.ts` 共 12 条用例，全部内存构造，无真实 demo / 视频 / 进程调用：

- 单次击杀前后留秒与起止钳制；
- 同 tick、相隔 2 s（合并）、相隔 30 s（分段）、相隔 3 s（合并且末段延长）四组对照；
- `deathNoticesDuration` 与其余开关按设置透传；
- 回合序列逐条、序号连续、起止对齐回合与死亡时刻、按选中回合过滤；
- 机位按 tick 锁定目标、中点补机位、tick 升序；
- 两种排序与编号（空列表、重复序号、跳号边界）；
- 样本 `Replay` 经适配层映射后编排不崩、数量合理、序号连续；slot ↔ 伪 steamId 双向闭环。

## 4. 批次 B：2D 板面（未搬运，待 Q-A 裁决）

清点范围：上游 `src/ui/match/viewer-2d/` + 两个 canvas hook。**本批次一行未搬。**

| 路径 | 文件数 | 行数 |
|---|---:|---:|
| `src/ui/match/viewer-2d/`（合计） | 71 | 5064 |
| ├ `drawing/` | 14 | 1237 |
| ├ `playback-bar/` | 21 | 1541 |
| ├ `teams-panel/` | 7 | 331 |
| ├ `bomb-damage/` | 8 | 234 |
| ├ `audio/` | 2 | 28 |
| ├ `rounds-bar/` | 2 | 47 |
| └ 根目录（reducer / context / provider / 状态机等） | 17 | 1646 |
| `src/ui/hooks/use-map-canvas.ts` | 1 | 146 |
| `src/ui/hooks/use-interactive-map-canvas.ts` | 1 | 248 |

**宿主依赖实测**（在 `b0d3258` 克隆内按 import 扫描，旧清单「仅 2 个文件有宿主依赖」的结论在本快照下不成立）：

- 硬运行时依赖（server 消息 / WebSocket / 路由 / store dispatch / node 设置）：`viewer-2d-loader.tsx`、`viewer-context.tsx`、`audio-selector-button.tsx`、`no-positions-found.tsx`、`use-viewer-state.ts`。
- 仅 i18n 依赖（`@lingui` 的 `Trans`，可替换为纯文案）：`audio-button.tsx`、`bomb-damage-settings.tsx`、`bomb-exploded-indicator.tsx`、`bomb-planted-indicator.tsx`、`drawing-button.tsx`、`freezetime-end-indicator.tsx`、`lower-radar-button.tsx`、`settings-button.tsx` 等。
- 两个 canvas hook 还依赖上游地图雷达读取（`use-get-map-radar-src`、`load-image-from-file-path`）与坐标换算工具，搬运时需接本仓库的雷达/文件链路。

上游这块用原生 canvas 2D，不依赖 pixi；是否接受原生 canvas 见第 8 节 Q-A。

## 5. 批次 C：热图（未搬运，M2 再议）

| 路径 | 文件数 | 行数 | 状态 |
|---|---:|---:|---|
| `src/ui/components/heatmap/` | 17 | 659 | 前端结构与交互，未搬运 |
| `src/node/database/heatmap/` | 13 | 916 | SQL 聚合口径；借口径不借实现，后续改 Rust 侧聚合或前端计算 |

## 6. 不搬清单（附本快照实测依据）

| 路径 | 实测依据 | 不搬原因 |
|---|---|---|
| `cs2-server-plugin/**` | 插件目录内递归查找 `LICENSE / LICENCE / COPYING / NOTICE` 文件 **0 个**；源码 `.cpp/.h` 顶部无 SPDX 或许可头；`.gitmodules` 声明子模块 `alliedmodders/s2sdk`（branch `cs2`），本浅克隆 `cs2-server-plugin/cs2-server-plugin/deps/` 为空，SDK 源码与其许可条款在克隆内**查不到、不可核对** | 依赖许可证不可控的 Source 2 SDK；功能上是游戏内插件画回放 UI，本项目不需要 |
| `csgo-server-plugin/**` | 同上：目录内无许可文件；`.gitmodules` 声明子模块 `alliedmodders/hl2sdk`（branch `csgo`），`deps/` 为空、许可不可核对 | 旧版 CS:GO 插件，SDK 许可不可控，功能不需要 |
| `src/node/**` | 实测 800 文件 / 32621 行；Electron 主进程、设置持久化、数据库、编排气泡等 | 与 Tauri + Rust 工作区架构冲突 |
| `src/preload/**` | 实测 4 文件 / 422 行；Electron preload IPC 桥 | 同上 |
| `src/server/**` | 实测 170 文件 / 6491 行；本地 WebSocket / HTTP 服务与渲染进程消息协议 | 同上 |
| `src/electron-main/**`（附带记录） | 实测 25 文件 / 1820 行；Electron 主进程壳 | 同上；不在绝对禁止清单内，但批次 A 未触碰 |
| 构建/本地化配置：`electron-builder.config.mjs`、`crowdin.yml`、`lingui.config.ts` | 根目录实测存在 | 构建体系不同（本仓库 Bun + Tauri + 自有文案），不搬 |

## 7. 与任务台账的映射

> 按本批次硬约束，**未修改 `../TASKS.md`**；以下两条编号先登记在本清单，待单独变更落入台账。

| 编号 | 目标 | 完成判据（命令 → 退出码） | 状态 |
|---|---|---|---|
| C-01 | 批次 A 移植：序列编排纯逻辑 + 本地适配层，不改动既有回放契约与渲染代码 | `bun run test:web` → 0，且 `../tests/csdm-sequences.test.ts` 全绿 | 本批次完成（待台账落账） |
| C-02 | 本清单重建：文件数与行数可被库存脚本复核 | `pwsh -NoLogo -NoProfile -File scripts/csdm-inventory.ps1` → 0（只读：核对 HEAD、批次 A 文件齐备、禁止目录未入库、重算 B/C 规模） | 本批次完成（待台账落账） |

既有任务与批次的对应关系：

| 任务 | 用哪批 |
|---|---|
| T-07 视频条 | 批次 A 的 `Sequence` 模型（起止 tick + 序号 + 机位） |
| T-09 / T-10 录制编排 | 批次 A + HLAE `mirv_streams`（采集侧仍待 Q-01） |
| 右栏 2D 固定板 | 批次 B `drawing/` + 两个 canvas hook（待 Q-A） |
| T-16 录制完成自动切 2D | 批次 B `viewer-2d-reducer.ts` / `viewer-2d-loader.tsx`（待 Q-A 与采集侧） |
| 十人视角轮换 | 批次 A 的 `playerCameras`：每条含 tick + 目标，可映射到本仓库 10 槽 |
| timing heatmap | 批次 C（未排期） |

## 8. 待决项与本批次绕开方式

- **Q-A（2D 板面用原生 canvas 还是 pixi）：未裁决。** 批次 A 不含任何渲染代码；批次 B 整体冻结，等待裁决后再决定是原样搬 canvas 绘制还是重写为 pixi。
- **Q-B（`Match` / `Kill` 模型直接采用 CSDM 形状，还是在 `src/replay/` 建适配层）：未裁决。** 批次 A 绕开方式：所有 CSDM 形状类型收在 `src/replay/csdm/` 自带目录内，**未改 `../src/replay/types.ts`**；`adapter.ts` 是本地临时适配，把我们的 `Replay` 映射进去。其中 `KillEvent.killer / victim` 是槽位号 slot，不是 steamId，适配层用伪 steamId `slot:<n>` 闭环；**这不代表 Q-B 的结论**，裁决后可能整体换掉这层。
- **风险 R-A**：上游迭代快。策略仍是「搬一次、锁 sha、不长期跟」；升级只在确实需要新能力时做。
- **风险 R-B**：`Video.trueView` 对应 CS2 官方 TrueView，开/关会让录制画面与选手当时所见不一致；录制参数必须显式定死并记录。批次 A 未触碰该字段的运行时取值。
- **风险 R-C**：`playerCameras` 切换粒度是 tick，切人瞬间若与播放头校正冲突可能出现跳变；接入时对齐既有小偏差策略，不在切人时做大跳。
