# 变更记录

本仓所有显著变更记录于此。格式遵循
[Keep a Changelog 1.1.0](https://keepachangelog.com/zh-CN/1.1.0/)，
版本号遵循 [SemVer](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### Added

- 2026-11-26：引入本仓治理骨架（CONTRIBUTING / SECURITY / CHANGELOG、文档索引、
  PR 模板、PowerShell 语法检查脚本与 Dependabot 依赖更新）。
- 2026-12-12：派生事实对账 `bun run facts`，并接入 `bun run verify`（`facts/reconcile`）：
  版本串跨产物、README 技术栈表与锁文件、文档内点名的仓库路径、README 命令行开关与
  crate 源码、`docs/README.md` 与 `docs/` 双向闭合、存量基线条数上限。
- 2026-12-12：新增 `docs/derived-facts.md`（哪类值听谁的、改完怎么反查）与
  `docs/fact-baseline.md`（已知差异与只降不升的上限）。

### Fixed

- 2026-12-12：工具链切换后的 Deno 残留——`CONTRIBUTING.md` 全部命令、文档索引里那条指向已删除的
  Deno 任务配置的索引行、PR 模板示例，改为 Bun。
- 2026-12-12：README 技术栈表的过期版本戳（Tauri 2.12.5 → 2.12.6、Rust 1.99.1 → 1.90）；
  `src-tauri/Cargo.toml` 的 `version` / `edition` / `rust-version` 改为继承 workspace，
  版本号只留一个所有者。
- 2026-12-12：README 路线图 S0 / S1 / S3 状态、G1–G4 说明、重复的坐标口径段、
  "只有 Mirage 有真记录验证"；`SECURITY.md` 的"只到骨架阶段"缺口描述。
- 2026-12-12：`MANIFEST.md` 的 workspace 成员数（2 → 6）、依赖表改为"声明约束 + 权威源"、
  删掉未安装的 `husky` / `lint-staged` 行、本地参考克隆路径不再写死。
- 2026-12-12：删除 `src-tauri/Cargo.lock`——workspace 根目录已有锁文件，这份副本的 tauri 解析版本
  停在 2.12.5，与根锁的 2.12.6 打架，同一个依赖两个所有者。
- 2026-12-12：`docs/third-party-notices.md` 不再写死"511 个依赖"这类计数，改指 `cargo deny` 判定动作。
