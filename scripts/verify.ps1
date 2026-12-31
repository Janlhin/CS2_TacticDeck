#requires -Version 7.4
<#
.SYNOPSIS
    唯一验收入口：文档结构、字段、链接、根目录白名单、脚本基线、派生事实、前端与 Rust 代码校验。

.DESCRIPTION
    任一步骤失败即整体失败（退出码 1）。禁止通过 --no-verify、注释检查或放宽规则等方式绕过。

.PARAMETER NoCargo
    跳过 Rust 相关步骤（无 Cargo.toml 时自动跳过）。

.PARAMETER NoExternal
    跳过外链可达性检查（离线环境或网络不稳定时使用，须在交付说明中标注「未验证」）。

.PARAMETER NoDocCommands
    跳过 README 命令块实跑。
#>
[CmdletBinding()]
param(
    [switch]$NoCargo,
    [switch]$NoExternal,
    [switch]$NoDocCommands
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$script:Failures = @()
$script:Steps = @()

# 固定工作目录：从任意目录调用时，相对路径（docs/、package.json 等）都按仓库根解析
Push-Location -LiteralPath $repo
try {

function Write-Step([string]$Name, [string]$Status, [string]$Detail = '') {
    $script:Steps += [pscustomobject]@{ Name = $Name; Status = $Status; Detail = $Detail }
    $line = '[{0}] {1}' -f $Status.PadRight(6), $Name
    if ($Detail) { $line += " — $Detail" }
    Write-Host $line
}

function Invoke-Step([string]$Name, [scriptblock]$Body) {
    Write-Step $Name 'RUN' ''
    try {
        $result = & $Body
        if ($result -is [array]) { $detail = ($result -join '; ') } else { $detail = [string]$result }
        Write-Step $Name 'PASS' $detail
    }
    catch {
        $script:Failures += "$Name : $($_.Exception.Message)"
        Write-Step $Name 'FAIL' $_.Exception.Message
    }
}

function Fail([string]$Message) { throw $Message }

# 调用外部命令并捕获退出码：stderr 重定向在 $ErrorActionPreference='Stop' 下会变成终止错误，
# 因此临时降级为 Continue，确保按真实退出码判定。
function Invoke-External([string]$Command, [string[]]$Arguments) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = & $Command @Arguments 2>&1
        $code = $LASTEXITCODE
    }
    finally { $ErrorActionPreference = $prev }
    return [pscustomobject]@{ Code = $code; Output = ($out | Out-String).Trim() }
}

# 已跟踪 + 未跟踪（排除 .gitignore）——只看 ls-files 会漏掉尚未 git add 的散落文件
function Get-RepoFiles {
    $files = & git -C $repo ls-files --cached --others --exclude-standard
    if ($LASTEXITCODE -ne 0) { Fail "git ls-files 失败（退出码 $LASTEXITCODE）" }
    @($files)
}

# ---------------------------------------------------------------- 1. 五个文档
Invoke-Step 'docs/five-files' {
    $required = @('README.md', 'AGENTS.md', 'DECISIONS.md', 'TASKS.md', 'MANIFEST.md')
    $missing = $required | Where-Object { -not (Test-Path -LiteralPath (Join-Path $repo $_)) }
    if ($missing) { Fail "缺少文档: $($missing -join ', ')" }
    $ag = (Get-Content -LiteralPath (Join-Path $repo 'AGENTS.md') | Measure-Object -Line).Lines
    if ($ag -gt 150) { Fail "AGENTS.md 超过 150 行（当前 $ag）" }
    "5 个文档齐；AGENTS.md $ag 行"
}

# ---------------------------------------------------------------- 2. README 字段
Invoke-Step 'docs/readme-fields' {
    $readme = Get-Content -LiteralPath (Join-Path $repo 'README.md') -Raw
    $fields = @(
        '## 它解决什么',
        '## 验收标准（可机器判定）',
        '## 技术栈与版本',
        '## 目录结构',
        '## 安装与运行',
        '## 已知限制'
    )
    $miss = @()
    foreach ($f in $fields) { if ($readme -notmatch [regex]::Escape($f)) { $miss += $f } }
    if ($miss) { Fail "README 缺少小节: $($miss -join ', ')" }
    if ($readme -match '暂无|待定') { Fail "README 含占位词（暂无/待定），不计为非空" }
    "$($fields.Count) 个小节齐且无占位词"
}

# ---------------------------------------------------------------- 3. 台账字段
Invoke-Step 'docs/ledger-fields' {
    $decisions = Get-Content -LiteralPath (Join-Path $repo 'DECISIONS.md') -Raw
    $blocks = [regex]::Matches($decisions, '(?ms)^## (D-\d+).*?(?=^## |\z)')
    if ($blocks.Count -lt 1) { Fail 'DECISIONS.md 无任何条目' }
    $need = @('**日期**', '**决策**', '**背景**', '**被采纳方案**', '**被否决的替代方案与理由**', '**影响范围**', '**复审条件**')
    foreach ($b in $blocks) {
        foreach ($n in $need) { if ($b.Value -notmatch [regex]::Escape($n)) { Fail "条目 $($b.Groups[1].Value) 缺少字段 $n" } }
    }
    $tasks = Get-Content -LiteralPath (Join-Path $repo 'TASKS.md') -Raw
    if ($tasks -notmatch '## 待裁决清单') { Fail 'TASKS.md 缺少「待裁决清单」' }
    if ($tasks -notmatch '期望退出码|→ 0') { Fail 'TASKS.md 条目缺少可机器判定的完成判据' }
    $manifest = Get-Content -LiteralPath (Join-Path $repo 'MANIFEST.md') -Raw
    if ($manifest -notmatch 'SHA256') { Fail 'MANIFEST.md 缺少 SHA256 字段' }
    if ($manifest -notmatch '许可结论') { Fail 'MANIFEST.md 缺少许可结论字段' }
    "$($blocks.Count) 条决策；任务与登记字段齐"
}

# ---------------------------------------------------------------- 4. 根目录白名单
Invoke-Step 'layout/root-whitelist' {
    $tracked = Get-RepoFiles
    if ($LASTEXITCODE -ne 0) { Fail 'git ls-files 失败（是否在 Git 仓库内？）' }
    $top = $tracked | ForEach-Object { ($_ -split '/')[0] } | Sort-Object -Unique
    $allowed = @(
        'README.md', 'AGENTS.md', 'DECISIONS.md', 'TASKS.md', 'MANIFEST.md',
        'LICENSE', 'CHANGELOG.md', 'CONTRIBUTING.md', 'SECURITY.md', 'NOTICE',
        'package.json', 'bun.lock', '.bun-version',
        'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml',
        '.gitignore', '.gitattributes', '.editorconfig', '.npmrc', '.env.example',
        'commitlint.config.mjs', 'tsconfig.json', 'eslint.config.mjs', 'vitest.config.mjs', 'playwright.config.mjs',
        '.github', '.husky', '.vscode', 'CODEOWNERS',
        'index.html', 'vite.config.ts', 'tsconfig.json', 'sass.config.json',
        'src', 'src-tauri',
        'tests',
        'docs', 'scripts', 'config', 'crates', 'apps'
    )
    $extra = @($top | Where-Object { $_ -notin $allowed })
    if ($extra.Count -gt 0) { Fail "根目录存在白名单外条目: $($extra -join ', ')" }
    "顶层 $($top.Count) 项，全部在白名单内"
}

# ---------------------------------------------------------------- 5. 脚本基线
Invoke-Step 'scripts/baseline' {
    $bad = (Get-RepoFiles) | Where-Object { $_ -match '\.(cmd|bat)$' }
    if ($bad) { Fail "存在 .cmd / .bat: $($bad -join ', ')" }
    # 递归覆盖 scripts/、.github/workflows/、.husky/；用拼接构造模式，避免本文件自身的检测规则被匹配到
    $dot = [char]46
    $pat = '(?i)\bcmd(?:\' + $dot + 'exe)?\s+/c\b|\bpowershell(?:\' + $dot + 'exe)?\s+-(?:NoLogo|NoProfile|File|Command|EncodedCommand)\b'
    $targets = @(Get-RepoFiles | Where-Object {
        $_ -match '^(scripts/|\.github/workflows/|\.husky/)' -and
        ($_ -match '\.(ps1|yml|yaml)$' -or $_ -match '^\.husky/[^/]+$')
    })
    $hits = @()
    foreach ($rel in $targets) {
        $full = Join-Path $repo $rel
        if (Test-Path -LiteralPath $full) { $hits += @(Select-String -LiteralPath $full -Pattern $pat) }
    }
    if ($hits.Count -gt 0) {
        Fail "脚本中出现 cmd / powershell 调用: $($hits[0].Path):$($hits[0].LineNumber)"
    }
    "$($targets.Count) 个脚本/CI/hook 文件；0 个 .cmd/.bat；未调用 cmd / powershell"
}

# ---------------------------------------------------------------- 5b. 前端依赖许可扫描
Invoke-Step 'web/license-scan' {
    $licenseScript = Join-Path $repo 'scripts/license-web.ps1'
    & pwsh -NoLogo -NoProfile -File $licenseScript
    if ($LASTEXITCODE -ne 0) { Fail "前端依赖许可扫描退出码 $LASTEXITCODE" }
    '前端依赖许可扫描通过（config/web-licenses.json）'
}

# ---------------------------------------------------------------- 6. 文档格式
Invoke-Step 'docs/format' {
    $md = (Get-RepoFiles) | Where-Object { $_ -match '\.md$' }
    $pairs = $md | Where-Object { Test-Path -LiteralPath (Join-Path $repo ($_ -replace '\.md$', '.adoc')) }
    if ($pairs) { Fail "存在同名 .adoc 并存: $($pairs -join ', ')" }
    "$($md.Count) 个 Markdown 文件，无 .adoc 并存"
}

# ---------------------------------------------------------------- 6b. 派生事实对账
Invoke-Step 'facts/reconcile' {
    $factsScript = Join-Path $repo 'scripts/facts.ps1'
    if (-not (Test-Path -LiteralPath $factsScript)) { Fail '缺少 scripts/facts.ps1' }
    $out = & pwsh -NoLogo -NoProfile -File $factsScript -Repo $repo 2>&1
    $text = ($out | Out-String).Trim()
    $lines = @($text -split "`r?`n")
    $checked = @($lines | Where-Object { $_ -match '^\[(PASS|FAIL)' }).Count
    if ($LASTEXITCODE -ne 0) {
        # 差异明细由 facts.ps1 自己打印，这里只带出摘要，避免把整份清单塞进一行
        $brief = @($lines | Where-Object { $_ -match '^\s+- ' }) -join ' ;; '
        Fail "派生事实与权威源不一致：$brief"
    }
    "$checked 组检查全部一致（版本串、技术栈、文档路径、命令行开关、文档索引、基线）"
}

# ---------------------------------------------------------------- 7. 文档 lint
Invoke-Step 'docs/lint' {
    $entry = Join-Path $repo 'node_modules/markdownlint-cli2/markdownlint-cli2.mjs'
    if (-not (Test-Path -LiteralPath $entry)) { Fail '未安装 markdownlint-cli2（先运行 bun install）' }
    # 与 docs/links-internal 一致：全部受版本控制的 Markdown 都过一遍，不写死清单
    $targets = @(Get-RepoFiles | Where-Object { $_ -match '\.md$' } | Sort-Object)
    if ($targets.Count -eq 0) { Fail '没有可校验的 Markdown 文件' }
    $r = Invoke-External 'bun' (@($entry, '--config', (Join-Path $repo 'config/markdownlint-cli2.jsonc')) + $targets)
    if ($r.Code -ne 0) { Fail "markdownlint-cli2 退出码 $($r.Code)：$($r.Output)" }
    "$($targets.Count) 个 Markdown 文件：零告警"
}

# ---------------------------------------------------------------- 8. 内部链接与锚点
Invoke-Step 'docs/links-internal' {
    $entry = Join-Path $repo 'node_modules/remark-cli/cli.js'
    if (-not (Test-Path -LiteralPath $entry)) { Fail '未安装 remark-cli（先运行 bun install）' }
    # 全部受版本控制的 Markdown 都过一遍：写死文件清单会漏掉新加的文档（漏掉的链接等于没查）
    $targets = @(Get-RepoFiles | Where-Object { $_ -match '\.md$' } | Sort-Object)
    if ($targets.Count -eq 0) { Fail '没有可校验的 Markdown 文件' }
    $out = & bun $entry --frail --quiet --use remark-validate-links @targets 2>&1
    $text = ($out | Out-String).Trim()
    # remark-cli 在部分环境下即使有 warning 也返回 0，因此以输出内容为准
    if ($LASTEXITCODE -ne 0 -or $text -match 'missing-heading|Cannot find|missing-file') {
        Fail "锚点或相对链接失效：$text"
    }
    "$($targets.Count) 个 Markdown 文件：锚点与相对链接全部可达"
}

# ---------------------------------------------------------------- 9. 外链
if (-not $NoExternal) {
    Invoke-Step 'docs/links-external' {
        $entry = Join-Path $repo 'node_modules/markdown-link-check/markdown-link-check'
        if (-not (Test-Path -LiteralPath $entry)) { Fail '未安装 markdown-link-check（先运行 bun install）' }
        & bun $entry --config (Join-Path $repo 'config/markdown-link-check.json') 'README.md' 'docs/third-party-notices.md'
        if ($LASTEXITCODE -ne 0) { Fail "markdown-link-check 退出码 $LASTEXITCODE" }
        '外链可达'
    }
}
else { Write-Step 'docs/links-external' 'SKIP' '按参数跳过（交付说明须标注未验证）' }

# ---------------------------------------------------------------- 10. README 命令块
if (-not $NoDocCommands) {
    Invoke-Step 'docs/commands' {
        $checker = Join-Path $repo 'scripts/check-doc-commands.ps1'
        if (-not (Test-Path -LiteralPath $checker)) { Fail '缺少 scripts/check-doc-commands.ps1' }
        $r = Invoke-External 'pwsh' @('-NoLogo', '-NoProfile', '-File', $checker, '-Repo', $repo)
        if ($r.Code -ne 0) { Fail "README 命令块验收失败（退出码 $($r.Code)）：$($r.Output)" }
        $r.Output
    }
}
else { Write-Step 'docs/commands' 'SKIP' '按参数跳过' }

# ---------------------------------------------------------------- 10b. 前端校验
Invoke-Step 'web/typecheck' {
    $r = Invoke-External 'bun' @('run', 'typecheck')
    if ($r.Code -ne 0) { Fail "bun run typecheck 退出码 $($r.Code)：$($r.Output)" }
    'TypeScript 类型检查通过'
}
Invoke-Step 'web/test:web' {
    $r = Invoke-External 'bun' @('run', 'test:web')
    if ($r.Code -ne 0) { Fail "bun run test:web 退出码 $($r.Code)：$($r.Output)" }
    '前端逻辑测试全部通过'
}
Invoke-Step 'web/build:web' {
    $r = Invoke-External 'bun' @('run', 'build:web')
    if ($r.Code -ne 0) { Fail "bun run build:web 退出码 $($r.Code)：$($r.Output)" }
    '前端构建通过'
}

# ---------------------------------------------------------------- 10c. npm 许可扫描
Invoke-Step 'npm/licenses' {
    $scanner = Join-Path $repo 'scripts/npm-licenses.ps1'
    if (-not (Test-Path -LiteralPath $scanner)) { Fail '缺少 scripts/npm-licenses.ps1' }
    $r = Invoke-External 'pwsh' @('-NoLogo', '-NoProfile', '-File', $scanner, '-Repo', $repo)
    if ($r.Code -ne 0) { Fail "npm 许可扫描未通过（退出码 $($r.Code)）：$($r.Output)" }
    $r.Output
}

# ---------------------------------------------------------------- 11. SemVer
Invoke-Step 'version/semver' {
    $pkgPath = Join-Path $repo 'package.json'
    if (-not (Test-Path -LiteralPath $pkgPath)) { Fail '缺少 package.json' }
    $v = (Get-Content -LiteralPath $pkgPath -Raw | ConvertFrom-Json).version
    $re = '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*)?(?:\+[0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*)?$'
    if ($v -notmatch $re) { Fail "版本号不合法: $v" }
    "版本 $v"
}

# ---------------------------------------------------------------- 11b. Bun 版本
Invoke-Step 'toolchain/bun' {
    $pin = Join-Path $repo '.bun-version'
    if (-not (Test-Path -LiteralPath $pin)) { Fail '缺少 .bun-version' }
    $want = (Get-Content -LiteralPath $pin -Raw).Trim()
    $bun = Get-Command bun -ErrorAction SilentlyContinue
    if (-not $bun) { Fail 'PATH 中找不到 bun' }
    $got = ((& bun --version 2>$null | Select-Object -First 1) + '').Trim()
    if (-not $got) { Fail 'bun --version 无输出' }
    if ($got -ne $want) {
        Fail "Bun 版本不符：.bun-version=$want，实际=$got（$($bun.Source)）"
    }
    "Bun $got，与 .bun-version 一致（$($bun.Source)）"
}

# ---------------------------------------------------------------- 12. Rust
$cargoManifest = Join-Path $repo 'src-tauri/Cargo.toml'
$workspaceManifest = Join-Path $repo 'Cargo.toml'
$hasCargo = Test-Path -LiteralPath $cargoManifest
# 根目录有 workspace 时统一按工作区校验，否则退回单包；cargo fmt 不认 --workspace
$inWorkspace = Test-Path -LiteralPath $workspaceManifest
if ($hasCargo -and -not $NoCargo) {
    Invoke-Step 'rust/fmt' {
        if ($inWorkspace) {
            & cargo fmt --all -- --check
        }
        else {
            & cargo fmt --manifest-path $cargoManifest --all -- --check
        }
        if ($LASTEXITCODE -ne 0) { Fail "cargo fmt 退出码 $LASTEXITCODE" }
        '格式一致'
    }
    Invoke-Step 'rust/clippy' {
        if ($inWorkspace) {
            & cargo clippy --workspace --all-targets -- -D warnings
        }
        else {
            & cargo clippy --manifest-path $cargoManifest --all-targets -- -D warnings
        }
        if ($LASTEXITCODE -ne 0) { Fail "cargo clippy 退出码 $LASTEXITCODE" }
        '零警告'
    }
    Invoke-Step 'rust/test' {
        if ($inWorkspace) {
            & cargo test --workspace --all
        }
        else {
            & cargo test --manifest-path $cargoManifest --all
        }
        if ($LASTEXITCODE -ne 0) { Fail "cargo test 退出码 $LASTEXITCODE" }
        '全部通过'
    }
    Invoke-Step 'rust/deny-licenses' {
        & cargo deny --config (Join-Path $repo 'config/deny.toml') check licenses
        if ($LASTEXITCODE -ne 0) { Fail "cargo deny 退出码 $LASTEXITCODE" }
        '许可扫描通过：allow 仅含实际出现的宽松许可，copyleft 仅自有包 exceptions'
    }
}
else {
    Write-Step 'rust/fmt' 'SKIP' '无 src-tauri/Cargo.toml 或按参数跳过'
    Write-Step 'rust/clippy' 'SKIP' '同上'
    Write-Step 'rust/test' 'SKIP' '同上'
    Write-Step 'rust/deny-licenses' 'SKIP' '同上'
}

# ---------------------------------------------------------------- 汇总
Write-Host ''
Write-Host ('=' * 62)
if ($script:Failures.Count -gt 0) {
    Write-Host "FAIL  共 $($script:Failures.Count) 项失败："
    $script:Failures | ForEach-Object { Write-Host "  - $_" }
    $exitCode = 1
}
else {
    Write-Host 'PASS  全部检查通过（唯一验收入口 bun run verify）'
    $exitCode = 0
}
}
finally { Pop-Location }
exit $exitCode
