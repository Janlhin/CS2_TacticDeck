# 贡献指南

## 环境要求

- PowerShell 7.4 或更高版本（`scripts/*.ps1` 首行声明 `#requires -Version 7.4`）。
- Bun 1.4.4（版本以 `.bun-version` 为准；`verify` 的 `toolchain/bun` 步骤会比对）。
- Rust 1.90 或更高（`rust-version` 由根 `Cargo.toml` 统一声明；仅构建 Tauri 壳时需要，纯前端改动可先不装）。
- 不需要 Node.js：前端工具链（Vite / TypeScript / Tauri CLI / 文档检查）都由 Bun 驱动。

## 初次上手

```powershell
bun install --frozen-lockfile
bun run hooks
```

## 提交前必跑

```powershell
bun run verify
```

`bun run verify` 是唯一验收入口，串联文档结构、字段、链接、根目录白名单、
脚本基线、派生事实对账、README 命令块逐行验收（`bun run hooks` 只读校验）、
前端 `typecheck` / `test:web` / `build:web`、npm 许可扫描，以及 `src-tauri/Cargo.toml`
存在时的 `cargo fmt` / `clippy` / `test` / `cargo deny`。
任一步失败都不得提交，禁止用 `--no-verify` 或注释检查的方式绕过。

## 常用任务

- `bun run facts`：只跑派生事实对账（版本串、技术栈、文档路径、命令行开关、文档索引、基线条数）。
- `bun run docs:check`：文档专项，不跑 Rust。
- `bun run dev`：在浏览器里起前端开发服务器。
- `bun run app:dev`：起 Tauri 桌面窗口。
- `bun run app:build`：打包可执行文件。
- `bun run typecheck`：`tsc --noEmit` 类型检查。
- `pwsh -NoLogo -NoProfile -File ./scripts/check-syntax.ps1`：纯语法解析全部 `.ps1`，
  不依赖 PSScriptAnalyzer 模块。

## 文档与事实

文档里出现的版本号、计数、路径、命令行开关，一律按 [派生事实对账](docs/derived-facts.md) 处理：
能从权威源对账的交给 `bun run facts`，一时改不掉的登记进 [存量差异基线](docs/fact-baseline.md)。
文档索引（`docs/README.md`）与 `docs/` 目录双向闭合，新增文档不登记会被 `verify` 拦下。

## 脚本基线

- 可执行脚本一律走 PowerShell 7.4+（`scripts/` 下的 `.ps1`），不允许 `.cmd` / `.bat`。
- 新增 `.ps1` 首行必须声明 `#requires -Version 7.x`。
- 脚本内不得调用 `cmd.exe` / `powershell.exe` 等第二解析器。

## 提交规范

- 采用 Conventional Commits：`type(scope): 摘要`。
- 一个 commit 只做一件事，不把重构和行为改动混在一起。
- 未真正接入的依赖不要提前写进 `package.json`，避免技术栈登记失真。

## PR 要求

- 从功能分支向 `main` 提 PR；PR 正文写清四节：变更摘要、本地验证命令与结果、
  CI 结论、风险与回滚。
- 未在本地跑过的检查不要在 PR 里写成"已通过"。
