# 存量差异基线

本文件登记**已知但本轮不修**的派生事实差异。规则见 [derived-facts.md](derived-facts.md) 第 7 节：只降不升。

**上限：8 条**

`bun run facts` 会数下面表格的行数：超过上限即失败。偿还一条就从表里删掉，并在同一提交里把上限减一。新增的 P0 / P1 不进这里，直接阻断合入。

| 位置 | 类别 | 级别 | 权威源 | 登记日期 | 现状 |
|---|---|---|---|---|---|
| `docs/engineering-standards.md:15` | 状态表 | P1 | `package.json` 的 devDependencies 里无 ESLint | 2026-12-12 | 未修：校验链把 ESLint 标为强制，前端实际只跑 `tsc --noEmit` + `bun test`；接入 ESLint 需独立提交并同步本条 |
| `docs/engineering-standards.md:16` | 状态表 | P1 | `package.json` 的 devDependencies 里无 Stylelint | 2026-12-12 | 未修：样式层标"有 UI 时强制"，实际 SCSS 只经 `sass` 编译，无 lint 通道 |
| `docs/engineering-standards.md:18` | 状态表 | P1 | `package.json` 的 devDependencies 里无 Playwright | 2026-12-12 | 未修：端到端标"有 UI 时强制"，实际只有纯逻辑单测，无浏览器端到端 |
| `CHANGELOG.md:8` | 计数与清单 | P1 | `git log --oneline --since=2026-11-16` 与 `TASKS.md` 已完成的 T-01…T-17 | 2026-12-12 | 未修：Unreleased 段只登记到 2026-11-26 的治理骨架，后续解析链路、2D 回放、打包均未入账 |
| `docs/third-party-notices.md:47` | 状态表 | P1 | `MANIFEST.md` 同一对象的登记行 | 2026-12-12 | 未修：`cs2-highlights-maker` 在许可表写"待核"，在来源登记里已写"仓库无 LICENSE = 未声明许可"，两处口径未统一 |
| `DECISIONS.md:104` | 状态表 | P2 | `DECISIONS.md` 的 D-016 | 2026-12-12 | 未修：D-009 的"状态"只写到"已被 D-015 取代"，而 D-015 本身已被 D-016 改判；决策日志是追加式，旧条目的指针待人工回填 |
| `DECISIONS.md:130` | 状态表 | P2 | `DECISIONS.md` 的 D-016 | 2026-12-12 | 未修：同上，D-011 的"状态"停在 D-015 |
| `TASKS.md:36` | 状态表 | P1 | `crates/tacticdeck-probe/src/main.rs:386` 的门槛是 `rate >= 98.0` | 2026-12-12 | 未修：T-03b 的完成判据写「命中率 ≥98%」，但同节实测表里 de_vertigo 97.5%、de_ancient 97.1%，与判据和工具门槛都不符；复现要本机那两份 demo，尚未重跑，因此不改判据也不改数字 |
