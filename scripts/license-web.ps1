#requires -Version 7.4
<#
.SYNOPSIS
    前端（bun/npm）依赖许可扫描：对照 config/web-licenses.json 判定每个已安装包的许可。

.DESCRIPTION
    调用 license-checker-rseidelsohn 输出全量依赖 JSON，逐包判定：
      - SPDX 表达式拆解后所有分支均在 allow 内 → 通过；
      - 包名命中 exceptions（配置中附理由）→ 登记放行；
      - 命中 forbidden、未识别、缺失许可 → 判失败，打印前 20 条明细。
    另校验 allow 清单中没有从未被任何包使用的条目（口径同 config/deny.toml）。

    退出码：全部通过 0；存在被拒包或未使用的 allow 条目 1。

.PARAMETER Path
    待扫描目录（默认仓库根）。供负例测试指向临时目录。
#>
[CmdletBinding()]
param(
    [string]$Path
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($Path)) { $Path = $repo }
$Path = Resolve-Path -LiteralPath $Path

$configPath = Join-Path $repo 'config/web-licenses.json'
$config = Get-Content -LiteralPath $configPath -Raw | ConvertFrom-Json
$allow = @($config.allow)
$forbiddenPrefixes = @($config.forbidden.prefixes)
$unrecognized = @($config.unrecognized)
$exceptions = @($config.exceptions)

$entry = Join-Path $repo 'node_modules/license-checker-rseidelsohn/bin/license-checker-rseidelsohn.js'
if (-not (Test-Path -LiteralPath $entry)) {
    Write-Host '未安装 license-checker-rseidelsohn（先运行 bun install）'
    exit 1
}

# ---------------------------------------------------------------------------
# 判定辅助：SPDX 表达式求值在 scripts/license-expression.psm1（可被负例测试直接复用）
# 口径：AND 全部分支通过才通过；OR 任一分支通过即通过（license 数组按 OR 拼接，双许可/多文件
#   混杂取最宽松分支，C-07 保留的口径）；forbidden（copyleft 红线）为硬拒绝——表达式任何位置
#   命中即整体拒绝，不因 OR 兜底放行（C-01）；括号按递归下降保留求值，严禁剥括号。
# ---------------------------------------------------------------------------

Import-Module (Join-Path $PSScriptRoot 'license-expression.psm1') -Force

function Split-PackageKey([string]$Key) {
    if ($Key -match '^(@[^@/]+/[^@]+|[^@]+)@(.+)$') {
        return [pscustomobject]@{ Name = $Matches[1]; Version = $Matches[2] }
    }
    return [pscustomobject]@{ Name = $Key; Version = '' }
}

# ---------------------------------------------------------------------------
# 扫描
# ---------------------------------------------------------------------------

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("web-licenses-{0}.json" -f ([guid]::NewGuid().ToString('N')))
try {
    & bun $entry --start $Path --json --out $tmp
    if ($LASTEXITCODE -ne 0) {
        Write-Host "license-checker-rseidelsohn 退出码 $LASTEXITCODE"
        exit 1
    }
    $scan = Get-Content -LiteralPath $tmp -Raw | ConvertFrom-Json
}
finally {
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
}

$records = @($scan.PSObject.Properties)
$exceptionByName = @{}
foreach ($ex in $exceptions) { $exceptionByName[$ex.package] = $ex }

$rejected = @()
$distribution = @{}
$usedAllow = @{}

foreach ($prop in $records) {
    $pkg = Split-PackageKey $prop.Name
    $rec = $prop.Value
    $rawLicenses = $rec.licenses
    if ($rawLicenses -is [array]) { $license = ($rawLicenses -join ' OR ').Trim() }
    elseif ($null -ne $rawLicenses) { $license = [string]$rawLicenses }
    else { $license = '' }

    $distKey = if ([string]::IsNullOrWhiteSpace($license)) { '<missing>' } else { $license }
    if ($distribution.ContainsKey($distKey)) { $distribution[$distKey]++ } else { $distribution[$distKey] = 1 }

    if ($exceptionByName.ContainsKey($pkg.Name)) {
        continue
    }

    $result = Test-LicenseExpression -Expression $license `
        -Allow $allow -ForbiddenPrefixes $forbiddenPrefixes -Unrecognized $unrecognized
    if (-not $result.Pass) {
        $rejected += [pscustomobject]@{
            Name    = $pkg.Name
            Version = $pkg.Version
            License = $distKey
            Path    = $rec.path
            Reason  = $result.Reason
        }
    }
    else {
        foreach ($leaf in [regex]::Matches($license, '[A-Za-z0-9.\-]+')) {
            $usedAllow[$leaf.Value] = $true
        }
    }
}

# allow 清单里从未被使用的条目（口径同 deny.toml 的 unused-allowed-license）
$unusedAllow = @($allow | Where-Object { -not $usedAllow.ContainsKey($_) })

# ---------------------------------------------------------------------------
# 报告
# ---------------------------------------------------------------------------

Write-Host "前端依赖许可扫描：$($records.Count) 个包（目录 $Path）"
Write-Host ''
Write-Host '许可分布：'
$distribution.GetEnumerator() | Sort-Object Value -Descending | ForEach-Object {
    Write-Host ("  {0,5}  {1}" -f $_.Value, $_.Key)
}

if ($unusedAllow.Count -gt 0) {
    Write-Host ''
    Write-Host "allow 清单存在未被使用的条目：$($unusedAllow -join ', ')"
}

if ($rejected.Count -gt 0) {
    Write-Host ''
    Write-Host "被拒 $($rejected.Count) 个包（前 20 条）："
    $rejected | Select-Object -First 20 | ForEach-Object {
        Write-Host ("  - {0}@{1} | {2} | {3} | {4}" -f $_.Name, $_.Version, $_.License, $_.Reason, $_.Path)
    }
    exit 1
}

if ($unusedAllow.Count -gt 0) { exit 1 }

Write-Host '许可扫描通过：无 forbidden、无未识别/缺失许可，allow 条目均在依赖树中出现'
exit 0
