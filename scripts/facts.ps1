#requires -Version 7.4
<#
.SYNOPSIS
    派生事实对账：版本戳、文档路径、文档索引与存量基线。只读仓库内权威源，不联网。

.DESCRIPTION
    仓库里凡是"从别处抄来的值"，都必须能指出权威源在哪；这个脚本负责把能机器对账的
    部分逐条比一遍，差异按"声明处 → 权威源 → 实测值"打印，任一条不一致即退出码 1。

    它不判定审查结论，只产出事实差异清单：能不能放行按 docs/derived-facts.md 的档位口径走。

.PARAMETER Repo
    仓库根目录，默认由脚本位置推导。

.PARAMETER ShowAll
    连通过的条目一起打印（默认只打印差异）。

.EXAMPLE
    pwsh -NoLogo -NoProfile -File scripts/facts.ps1
#>
[CmdletBinding()]
param(
    [string]$Repo = (Split-Path -Parent $PSScriptRoot),
    [switch]$ShowAll
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath $Repo).Path
$script:Diffs = @()
$script:Checks = @()
$script:Local = 0

function Write-Check([string]$Name, [string]$Status, [string]$Detail = '') {
    $script:Checks += [pscustomobject]@{ Name = $Name; Status = $Status; Detail = $Detail }
    $line = '[{0}] {1}' -f $Status.PadRight(6), $Name
    if ($Detail) { $line += " — $Detail" }
    Write-Host $line
}

function Add-Diff([string]$Where, [string]$Claim, [string]$Authority, [string]$Actual) {
    $script:Local += 1
    $script:Diffs += [pscustomobject]@{ Where = $Where; Claim = $Claim; Authority = $Authority; Actual = $Actual }
}

function Invoke-Check([string]$Name, [scriptblock]$Body) {
    Write-Check $Name 'RUN'
    $script:Local = 0
    try {
        $detail = & $Body
        if ($script:Local -gt 0) { Write-Check $Name 'FAIL' "$($script:Local) 处不一致" }
        else { Write-Check $Name 'PASS' $detail }
    }
    catch {
        Add-Diff $Name '(检查本身失败)' '—' $_.Exception.Message
        Write-Check $Name 'FAIL' $_.Exception.Message
    }
}

function Get-RepoText([string]$Relative) {
    $path = Join-Path $repo $Relative
    if (-not (Test-Path -LiteralPath $path)) { throw "缺少文件: $Relative" }
    Get-Content -LiteralPath $path -Raw
}

# 表格里的第一个版本号（允许两段，如 rust-version 的 1.90）；取不到返回 $null
function Get-SemVer([string]$Text) {
    $m = [regex]::Match($Text, '\d+\.\d+(?:\.\d+)?')
    if ($m.Success) { return $m.Value }
    return $null
}

# 从 MARKDOWN 表格里按首列标签取整行各列（去空白），取不到返回 $null
function Get-TableRow([string]$Markdown, [string]$Label) {
    $pattern = '(?m)^\|\s*' + [regex]::Escape($Label) + '\s*\|(.*)$'
    $m = [regex]::Match($Markdown, $pattern)
    if (-not $m.Success) { return $null }
    $cells = @($m.Groups[1].Value -split '\|' | ForEach-Object { $_.Trim() })
    return $cells
}

# Cargo.lock：name → 版本列表
function Get-CargoLockVersions {
    $text = Get-RepoText 'Cargo.lock'
    $map = @{}
    foreach ($b in [regex]::Matches($text, '(?ms)^\[\[package\]\]\r?\n(.*?)(?=^\[\[package\]\]|\z)')) {
        $name = [regex]::Match($b.Groups[1].Value, '(?m)^name = "([^"]+)"')
        $ver = [regex]::Match($b.Groups[1].Value, '(?m)^version = "([^"]+)"')
        if ($name.Success -and $ver.Success) {
            $key = $name.Groups[1].Value
            if (-not $map.ContainsKey($key)) { $map[$key] = @() }
            $map[$key] += $ver.Groups[1].Value
        }
    }
    return $map
}

# bun.lock：包名 → 解析后的版本
function Get-BunLockVersion([string]$Package) {
    $text = Get-RepoText 'bun.lock'
    $esc = [regex]::Escape($Package)
    $m = [regex]::Match($text, '"' + $esc + '": \["' + $esc + '@([^"]+)"')
    if ($m.Success) { return $m.Groups[1].Value }
    return $null
}

function Get-TomlValue([string]$Text, [string]$Section, [string]$Key, [string]$WorkspaceText = '') {
    $m = [regex]::Match($Text, '(?ms)^\[' + [regex]::Escape($Section) + '\]\r?\n(.*?)(?=^\[|\z)')
    if (-not $m.Success) { return $null }
    $body = $m.Groups[1].Value
    $k = [regex]::Match($body, '(?m)^\s*' + [regex]::Escape($Key) + '\s*=\s*"([^"]+)"')
    if ($k.Success) { return $k.Groups[1].Value }
    # 继承写法 key.workspace = true：值由 workspace.package 提供
    $inherit = [regex]::Match($body, '(?m)^\s*' + [regex]::Escape($Key) + '\.workspace\s*=\s*true')
    if ($inherit.Success -and $WorkspaceText) { return Get-TomlValue $WorkspaceText 'workspace.package' $Key }
    return $null
}

# ---------------------------------------------------------------- 1. 版本串跨产物
Invoke-Check 'facts/version-string' {
    $pkg = (Get-RepoText 'package.json' | ConvertFrom-Json).version
    $rootToml = Get-RepoText 'Cargo.toml'
    $ws = Get-TomlValue $rootToml 'workspace.package' 'version'
    $tauriCargo = Get-RepoText 'src-tauri/Cargo.toml'
    $tauriVer = Get-TomlValue $tauriCargo 'package' 'version' $rootToml
    $tauriConf = (Get-RepoText 'src-tauri/tauri.conf.json' | ConvertFrom-Json).version
    $readme = Get-RepoText 'README.md'
    $readmeVer = Get-SemVer ([regex]::Match($readme, '当前版本\s*`([^`]+)`').Groups[1].Value)

    $pairs = @(
        @{ Where = 'package.json:version'; Claim = $pkg; Authority = 'package.json' },
        @{ Where = 'Cargo.toml:[workspace.package].version'; Claim = $ws; Authority = 'Cargo.toml' },
        @{ Where = 'src-tauri/Cargo.toml:[package].version'; Claim = $tauriVer; Authority = 'src-tauri/Cargo.toml' },
        @{ Where = 'src-tauri/tauri.conf.json:version'; Claim = $tauriConf; Authority = 'src-tauri/tauri.conf.json' },
        @{ Where = 'README.md 当前版本'; Claim = $readmeVer; Authority = 'package.json' }
    )
    foreach ($p in $pairs) {
        if ($p.Claim -ne $pkg) { Add-Diff $p.Where $p.Claim $p.Authority "$($p.Authority) = $pkg" }
    }
    if ($script:Local -gt 0) { return }
    "五处版本串一致：$pkg"
}

# ---------------------------------------------------------------- 2. 技术栈表 vs 锁文件
Invoke-Check 'facts/stack-versions' {
    $readme = Get-RepoText 'README.md'
    $cargo = Get-CargoLockVersions
    $rootCargo = Get-RepoText 'Cargo.toml'
    $rustWanted = Get-TomlValue $rootCargo 'workspace.package' 'rust-version'

    $targets = @(
        @{ Label = '语言（后端）'; Authority = "Cargo.toml rust-version=$rustWanted"; Actual = $rustWanted },
        @{ Label = '语言（前端）'; Authority = "bun.lock typescript"; Actual = (Get-BunLockVersion 'typescript') },
        @{ Label = '桌面壳'; Authority = "Cargo.lock tauri"; Actual = (@($cargo['tauri'])[-1]) },
        @{ Label = '前端框架'; Authority = "bun.lock react"; Actual = (Get-BunLockVersion 'react') },
        @{ Label = '构建器'; Authority = "bun.lock vite"; Actual = (Get-BunLockVersion 'vite') },
        @{ Label = '状态层'; Authority = "bun.lock zustand"; Actual = (Get-BunLockVersion 'zustand') },
        @{ Label = '2D 渲染'; Authority = "bun.lock pixi.js"; Actual = (Get-BunLockVersion 'pixi.js') },
        @{ Label = '样式'; Authority = "bun.lock sass"; Actual = (Get-BunLockVersion 'sass') },
        @{ Label = '包管理与工具链'; Authority = '.bun-version'; Actual = (Get-RepoText '.bun-version').Trim() },
        @{ Label = 'demo 解析（主）'; Authority = "Cargo.lock source2-demo"; Actual = (@($cargo['source2-demo'])[-1]) }
    )

    $checked = 0
    foreach ($t in $targets) {
        $cells = Get-TableRow $readme $t.Label
        $where = 'README.md 技术栈表 / ' + $t.Label
        if (-not $cells) { Add-Diff $where '(缺少该行)' $t.Authority '—'; continue }
        $claim = Get-SemVer $cells[1]
        if (-not $claim) { Add-Diff $where "版本列无可解析版本: $($cells[1])" $t.Authority "$($t.Actual)"; continue }
        if (-not $t.Actual) { Add-Diff $where $claim $t.Authority '(权威源取不到版本)'; continue }
        if ($claim -ne $t.Actual) { Add-Diff $where $claim $t.Authority $t.Actual }
        $checked++
    }
    "已对账 $checked 项；权威源：锁文件与 Cargo.toml"
}

# ---------------------------------------------------------------- 3. 文档内仓库路径
Invoke-Check 'facts/doc-paths' {
    # 运行产物、反例名与仓库外对象：文档提到它们不等于断言仓库里有这个文件
    $allow = @('replay.json', 'map-profile.json', 'test_demo.dem', 'SHA256SUMS', 'NOTES.md')
    # 决策日志与变更日志记的是当时动作（含"删除了什么"），csdm 清单描述的是上游文件树，
    # 三者都不是对现状的断言
    $skipFiles = @('DECISIONS.md', 'CHANGELOG.md', 'docs/csdm-reuse-plan.md')
    $mdFiles = @(& git -C $repo ls-files '*.md')
    if ($LASTEXITCODE -ne 0) { throw "git ls-files 失败（退出码 $LASTEXITCODE）" }
    $mdFiles = @($mdFiles | Where-Object { $skipFiles -notcontains $_ })

    $scanned = 0
    foreach ($rel in $mdFiles) {
        $lines = Get-Content -LiteralPath (Join-Path $repo $rel)
        for ($i = 0; $i -lt $lines.Count; $i++) {
            foreach ($m in [regex]::Matches($lines[$i], '(?<!`)`([^`\r\n]+)`(?!`)')) {
                $token = $m.Groups[1].Value.Trim()
                if ($token -match '[<>*?$:\\|{}\[\]]' -or $token -match '\s' -or $token -match '^https?:') { continue }
                if ($token -match '^#') { continue }
                $isPath = $token -match '^(docs|scripts|config|crates|src|src-tauri|tests|\.github|\.husky)/'
                $isFileName = $token -match '^[A-Za-z0-9._-]+\.(md|json|toml|lock|ps1|ts|tsx|rs|yml|yaml|scss|html|mjs|png|ico)$'
                if (-not ($isPath -or $isFileName)) { continue }
                if ($allow -contains $token) { continue }

                $pathPart = ($token -split '#')[0]
                if (-not $pathPart) { continue }
                if (Test-Path -LiteralPath (Join-Path $repo $pathPart)) { $scanned++; continue }
                if ($pathPart -match '/$') { Add-Diff "$rel`:$($i + 1)" $token '文件系统' '目录不存在'; continue }
                # 只写了文件名（如 build.ps1）：仓库内任一目录有同名文件即算命中
                $sameName = Get-ChildItem -LiteralPath $repo -Recurse -File -Filter (Split-Path -Leaf $pathPart) -ErrorAction SilentlyContinue |
                    Where-Object { $_.FullName -notmatch '\\node_modules\\|\\\.git\\|\\target\\' }
                if ($sameName) { $scanned++; continue }
                Add-Diff "$rel`:$($i + 1)" $token '文件系统' '路径不存在'
            }
        }
    }
    "扫了 $($mdFiles.Count) 个 Markdown 文件、$scanned 处路径命中（跳过 $($skipFiles.Count) 份非现状文档）"
}

# ---------------------------------------------------------------- 3b. README 里的命令行开关
Invoke-Check 'facts/cli-flags' {
    # 这两个入口尚在规划中，README 已明说"未实现"；实现后本表可删，检查照样通过
    $planned = @('--sync-test', '--round')
    $readme = Get-RepoText 'README.md'
    $srcText = (Get-ChildItem -LiteralPath (Join-Path $repo 'crates') -Recurse -File -Filter '*.rs' |
        ForEach-Object { Get-Content -LiteralPath $_.FullName -Raw }) -join "`n"

    $flags = @()
    $n = 0
    foreach ($line in ($readme -split "`r?`n")) {
        $n++
        if ($line -notmatch 'tacticdeck-(probe|record)' -and $line -notmatch '^\s*[-*]\s+`--') { continue }
        foreach ($m in [regex]::Matches($line, '`(--[a-z0-9][a-z0-9-]+)')) {
            $flag = $m.Groups[1].Value
            if ($flags -notcontains $flag) { $flags += $flag }
            if ($planned -contains $flag) { continue }
            if ($srcText -notmatch ('"' + [regex]::Escape($flag) + '"')) {
                Add-Diff "README.md:$n" $flag 'crates/*/src/*.rs' '源码里没有这个开关'
            }
        }
    }
    if ($script:Local -gt 0) { return }
    "对账 $($flags.Count) 个开关，其中 $($planned.Count) 个标注为规划中（$($planned -join ' / ')）"
}

# ---------------------------------------------------------------- 4. 文档索引双向闭合
Invoke-Check 'facts/doc-index' {
    $index = Get-RepoText 'docs/README.md'
    $real = @(& git -C $repo ls-files 'docs/*.md' | ForEach-Object { $_ -replace '^docs/', '' } | Where-Object { $_ -ne 'README.md' })
    if ($LASTEXITCODE -ne 0) { throw "git ls-files 失败（退出码 $LASTEXITCODE）" }
    $listed = @([regex]::Matches($index, '\]\(([^)#]+)\)') | ForEach-Object { $_.Groups[1].Value } |
        Where-Object { $_ -match '^[A-Za-z0-9._-]+\.md$' })
    foreach ($f in $real) {
        if ($listed -notcontains $f) { Add-Diff 'docs/README.md' "(索引缺 $f)" 'docs/ 目录' "docs/$f 未登记" }
    }
    foreach ($f in $listed) {
        if (-not (Test-Path -LiteralPath (Join-Path $repo "docs/$f"))) { Add-Diff 'docs/README.md' "(索引指向不存在的 docs/$f)" 'docs/ 目录' '文件不存在' }
    }
    if ($script:Local -gt 0) { return }
    "docs/ 下 $($real.Count) 份文档与索引表双向闭合"
}

# ---------------------------------------------------------------- 5. 存量基线
Invoke-Check 'facts/baseline' {
    $baselineRel = 'docs/fact-baseline.md'
    $text = Get-RepoText $baselineRel
    $capMatch = [regex]::Match($text, '上限：\s*(\d+)\s*条')
    if (-not $capMatch.Success) { throw "基线文件缺少「上限：N 条」声明（只降不升的判据）" }
    $cap = [int]$capMatch.Groups[1].Value
    $rows = @([regex]::Matches($text, '(?m)^\|\s*`([^`]+)`\s*\|') | ForEach-Object { $_.Groups[1].Value })
    foreach ($r in $rows) {
        $file = ($r -split ':')[0]
        if (-not (Test-Path -LiteralPath (Join-Path $repo $file))) { Add-Diff $baselineRel "基线条目 $r" '文件系统' '被登记的文件不存在（基线过期）' }
    }
    if ($rows.Count -gt $cap) { Add-Diff $baselineRel "基线条目 $($rows.Count) 条" "上限 $cap 条" '超出上限：只降不升' }
    if ($script:Local -gt 0) { return }
    "基线 $($rows.Count) 条，未超上限 $cap 条"
}

# ---------------------------------------------------------------- 汇总
if ($script:Diffs.Count -gt 0) {
    Write-Host ''
    Write-Host '差异清单（声明处 | 声明值 | 权威源 | 实测值）：'
    foreach ($d in $script:Diffs) {
        Write-Host ('  - {0} | {1} | {2} | {3}' -f $d.Where, $d.Claim, $d.Authority, $d.Actual)
    }
    Write-Host ''
    Write-Host "FAIL  共 $($script:Diffs.Count) 处与权威源不一致；处置口径见 docs/derived-facts.md"
    exit 1
}

Write-Host ''
Write-Host 'PASS  派生事实与权威源一致（版本串、技术栈、文档路径、文档索引、存量基线）'
exit 0
