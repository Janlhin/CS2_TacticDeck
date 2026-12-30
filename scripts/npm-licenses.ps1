#requires -Version 7.4
<#
.SYNOPSIS
    npm 依赖许可扫描：逐包读取 node_modules 的 package.json#license，按白名单判定。

.DESCRIPTION
    与 config/deny.toml 的口径一致：allow 列表只收录安装树中实际出现的宽松/弱 copyleft 许可，
    列入却未被任何包使用的许可直接判失败；缺失 license 字段或不在 allow 列表中的包一律拒绝。
    逐项定性理由见 docs/third-party-notices.md 第 5 节。

.PARAMETER Repo
    仓库根目录，默认由脚本位置推导。
#>
[CmdletBinding()]
param(
    [string]$Repo = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath $Repo).Path
$nodeModules = Join-Path $repo 'node_modules'
$allowPath = Join-Path $repo 'config/npm-licenses.json'
if (-not (Test-Path -LiteralPath $nodeModules)) { throw "未安装前端依赖：$nodeModules（先运行 bun install）" }
if (-not (Test-Path -LiteralPath $allowPath)) { throw "缺少许可白名单：$allowPath" }

$allow = @((Get-Content -LiteralPath $allowPath -Raw | ConvertFrom-Json).allow | ForEach-Object { $_.Trim() })
$packages = [System.Collections.Generic.List[object]]::new()

function Scan-Tree([string]$Dir) {
    foreach ($entry in Get-ChildItem -LiteralPath $Dir -Force -ErrorAction SilentlyContinue) {
        if ($entry.Name -in @('.bin', '.cache', '.bun')) { continue }
        if (-not $entry.PSIsContainer) { continue }
        if ($entry.Name.StartsWith('@')) {
            Scan-Tree $entry.FullName
            continue
        }
        $pkgJson = Join-Path $entry.FullName 'package.json'
        if (Test-Path -LiteralPath $pkgJson) {
            try {
                $pkg = Get-Content -LiteralPath $pkgJson -Raw | ConvertFrom-Json
                $lic = $pkg.license
                if ($lic -is [pscustomobject]) { $lic = $lic.type }
                $packages.Add([pscustomobject]@{
                    Name = [string]$pkg.name
                    Version = [string]$pkg.version
                    License = if ($null -eq $lic) { '' } else { ([string]$lic).Trim() }
                })
            }
            catch {
                throw "解析失败 $pkgJson : $($_.Exception.Message)"
            }
        }
        $nested = Join-Path $entry.FullName 'node_modules'
        if (Test-Path -LiteralPath $nested) { Scan-Tree $nested }
    }
}

Scan-Tree $nodeModules
if ($packages.Count -eq 0) { throw 'node_modules 中未找到任何包（先运行 bun install）' }

$problems = [System.Collections.Generic.List[string]]::new()
$seen = @{}
foreach ($p in $packages) {
    if (-not $p.License) {
        $problems.Add("$($p.Name)@$($p.Version) | (缺失 license 字段) | $allowPath")
        continue
    }
    if ($p.License -notin $allow) {
        $problems.Add("$($p.Name)@$($p.Version) | $($p.License) | $allowPath 未收录")
    }
    $seen[$p.License] = $true
}
foreach ($lic in $allow) {
    if (-not $seen.ContainsKey($lic)) {
        $problems.Add("(未使用的白名单许可) | $lic | 安装树中无包使用，按只降不升口径移除")
    }
}

if ($problems.Count -gt 0) {
    Write-Host "npm 许可扫描未通过，共 $($problems.Count) 项："
    $problems | ForEach-Object { Write-Host "  - $_" }
    exit 1
}

$groups = $packages | Group-Object License | Sort-Object Count -Descending
$detail = ($groups | ForEach-Object { "$($_.Name)=$($_.Count)" }) -join ', '
Write-Host "npm 许可扫描通过：$($packages.Count) 个包、$($groups.Count) 类许可（$detail）"
exit 0
