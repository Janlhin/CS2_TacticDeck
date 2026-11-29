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
# 判定辅助
# ---------------------------------------------------------------------------

function Split-PackageKey([string]$Key) {
    if ($Key -match '^(@[^@/]+/[^@]+|[^@]+)@(.+)$') {
        return [pscustomobject]@{ Name = $Matches[1]; Version = $Matches[2] }
    }
    return [pscustomobject]@{ Name = $Key; Version = '' }
}

function Test-Forbidden([string]$Token) {
    foreach ($prefix in $forbiddenPrefixes) {
        if ($Token.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { return $true }
    }
    return $false
}

function Test-Leaf([string]$Token) {
    $t = $Token.Trim()
    if ([string]::IsNullOrWhiteSpace($t)) {
        return [pscustomobject]@{ Pass = $false; Reason = '许可缺失（package.json 未声明 license）' }
    }
    if ($unrecognized -contains $t) {
        return [pscustomobject]@{ Pass = $false; Reason = "未识别/无许可声明（$t）" }
    }
    if (Test-Forbidden $t) {
        return [pscustomobject]@{ Pass = $false; Reason = "命中禁止许可 $t" }
    }
    if ($allow -contains $t) {
        return [pscustomobject]@{ Pass = $true; Reason = '' }
    }
    return [pscustomobject]@{ Pass = $false; Reason = "未登记许可 $t" }
}

function Test-Expression([string]$Expression) {
    $e = $Expression.Trim() -replace '[()]', ''
    if ([string]::IsNullOrWhiteSpace($e)) {
        return [pscustomobject]@{ Pass = $false; Reason = '许可缺失（package.json 未声明 license）' }
    }
    # SPDX 运算符必须大写；用大小写敏感匹配，避免把 "GPL-3.0-or-later" 中的 or 误判为 OR
    if ($e -cmatch '\bOR\b') {
        $branches = $e -csplit '\s+OR\s+'
        foreach ($branch in $branches) {
            $r = Test-Expression $branch
            if ($r.Pass) { return $r }
            $last = $r
        }
        return $last
    }
    if ($e -cmatch '\bAND\b') {
        $branches = $e -csplit '\s+AND\s+'
        foreach ($branch in $branches) {
            $r = Test-Expression $branch
            if (-not $r.Pass) { return $r }
        }
        return [pscustomobject]@{ Pass = $true; Reason = '' }
    }
    return Test-Leaf $e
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

    $result = Test-Expression $license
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
