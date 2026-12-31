# 文档索引

本目录是仓库文档与源码入口的地图，只索引仓库里真实存在的文件。

| 文档 | 用途 | 路径 |
|---|---|---|
| 项目说明 | 定位、验收标准、技术栈、目录结构、已知限制与路线图 | [README.md](../README.md) |
| AI 协作目录 | 强制命令入口、禁止清单与条款锚点（行数上限 150） | [AGENTS.md](../AGENTS.md) |
| 工程规范 | 仓库规则全文（校验链、约束、口径） | [engineering-standards.md](engineering-standards.md) |
| 派生事实对账 | 哪类值听谁的、改完怎么反查派生处、差异档位与基线规则 | [derived-facts.md](derived-facts.md) |
| 存量差异基线 | 已知但本轮不修的差异，附条数上限（只降不升） | [fact-baseline.md](fact-baseline.md) |
| 第三方许可边界 | 组件许可与再分发边界判定 | [third-party-notices.md](third-party-notices.md) |
| 决策日志 | 追加式记录采纳方案、否决方案与理由 | [DECISIONS.md](../DECISIONS.md) |
| 任务台账 | 任务队列与待裁决清单，判据可机器判定 | [TASKS.md](../TASKS.md) |
| 来源登记 | 第三方二进制 / 源码的 URL、版本、SHA256 与许可结论 | [MANIFEST.md](../MANIFEST.md) |
| replay.json 字段 | 导出产物 `replay.json` 的字段、单位、实测值与校验清单 | [replay-json-fields.md](replay-json-fields.md) |
| 录像轨清单 | T-07 视频条的清单契约、懒加载与切主规则 | [video-track-manifest.md](video-track-manifest.md) |
| 视频 tick 同步层 | `src/replay/sync.ts` 的时间基、tick ↔ 秒映射、seek 容差与 Rust `TickClock` 的职责边界 | [video-sync.md](video-sync.md) |
| CSDM 复用清单 | 从 `cs-demo-manager` 拿什么、怎么拿、改哪里 | [csdm-reuse-plan.md](csdm-reuse-plan.md) |
| 贡献指南 | 环境要求、上手步骤、提交前检查、提交与 PR 规范 | [CONTRIBUTING.md](../CONTRIBUTING.md) |
| 安全策略 | 威胁范围、私密报告渠道、已知缺口与安全默认 | [SECURITY.md](../SECURITY.md) |
| 变更记录 | 各版本显著变更 | [CHANGELOG.md](../CHANGELOG.md) |
| Bun 版本锁 | 工具链版本守卫值（`verify` 的 `toolchain/bun` 步骤比对） | [.bun-version](../.bun-version) |
| 前端依赖登记 | npm 依赖与版本（由 Bun 安装驱动） | [package.json](../package.json) |
| 验收入口脚本 | 唯一校验链：文档、链接、白名单、脚本基线、派生事实、前端与 npm 许可、Rust 检查 | [scripts/verify.ps1](../scripts/verify.ps1) |
| npm 许可扫描脚本 | 逐包核对 `node_modules` 的 `package.json#license` 与白名单 | [scripts/npm-licenses.ps1](../scripts/npm-licenses.ps1) |
| 事实对账脚本 | 版本串、技术栈、文档路径、命令行开关、文档索引与基线 | [scripts/facts.ps1](../scripts/facts.ps1) |
