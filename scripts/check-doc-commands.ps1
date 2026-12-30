#requires -Version 7.4
<#
.SYNOPSIS
    README ```powershell 代码块逐条验收：逐行执行、逐条检查退出码，不改写用户 .git/config。

.DESCRIPTION
    - 仅当整块非空行全部是 verify 递归入口时才跳过（防止含 exit 1 的块借递归保护绕过）。
    - 其余命令按行拆分后单独启动子 pwsh，任一行退出码非 0 即整体失败。
    - 会改写 git 配置的命令（bun run hooks / git config 写操作）只做只读校验，不执行。

.PARAMETER Repo
    仓库根目录，默认由脚本位置推导。
#>
[CmdletBinding()]
param(
    [string]$Repo = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath $Repo).Path
$readmePath = Join-Path $repo 'README.md'
if (-not (Test-Path -LiteralPath $readmePath)) { throw "缺少 $readmePath" }

$readme = Get-Content -LiteralPath $readmePath -Raw
$blocks = [regex]::Matches($readme, '(?ms)```powershell\r?\n(.*?)```')
if ($blocks.Count -eq 0) { throw 'README 无 powershell 代码块' }

# 纯递归入口（整块每条非空行都是 verify 调用）才跳过；含其它命令的块必须逐行执行
$recursivePat = '^\s*(?:bun\s+(?:run\s+)?verify(?::\w+)?(?:\s|$)|pwsh[^\r\n]*scripts[/\\]verify\.ps1(?:\s|$))'
$executed = 0
$skipped = 0
$readOnly = 0

Push-Location -LiteralPath $repo
try {
    foreach ($b in $blocks) {
        $lines = @($b.Groups[1].Value -split "`r?`n" | ForEach-Object { $_.Trim() } |
            Where-Object { $_ -ne '' -and -not $_.StartsWith('#') })
        if ($lines.Count -eq 0) { continue }
        if (@($lines | Where-Object { $_ -notmatch $recursivePat }).Count -eq 0) { $skipped++; continue }
        $n = 0
        foreach ($line in $lines) {
            $n++
            # 混合块里的递归入口行同样跳过，其余行逐条执行并判退出码
            if ($line -match $recursivePat) { $skipped++; continue }
            # 只读验收：绝不执行会改写用户 .git/config 的 hooks 安装命令，改为校验其配置真实性
            if ($line -match '(?i)(?:^|\s)(?:bun\s+run\s+hooks(?:\s|$)|git\s+config\b)' -and
                $line -notmatch '(?i)^git\s+config\s+--(?:get|list|get-all)\b') {
                $pkgPath = Join-Path $repo 'package.json'
                if (-not (Test-Path -LiteralPath $pkgPath)) { throw "只读校验失败: $line（缺少 package.json）" }
                $pkg = Get-Content -LiteralPath $pkgPath -Raw | ConvertFrom-Json
                $hookScript = $pkg.scripts.hooks
                if (-not $hookScript -or -not (Test-Path -LiteralPath (Join-Path $repo '.husky'))) {
                    throw "只读校验失败: $line（package.json#scripts.hooks 或 .husky 缺失）"
                }
                if ($line -match 'bun\s+run\s+hooks' -and $hookScript -ne 'git config core.hooksPath .husky') {
                    throw "只读校验失败: $line（与 package.json#scripts.hooks 不一致）"
                }
                Write-Host "[只读] 跳过 $line（不改写 .git/config）"
                $readOnly++
                continue
            }
            # 每条命令单独启动子 pwsh，并在退出码非 0 时立刻失败，防止前序失败被后序成功掩盖
            $scriptText = "`$ErrorActionPreference = 'Stop';`n$line`nif (`$null -ne `$LASTEXITCODE -and `$LASTEXITCODE -ne 0) { exit `$LASTEXITCODE }"
            $prev = $ErrorActionPreference
            $ErrorActionPreference = 'Continue'
            try {
                $out = & pwsh -NoLogo -NoProfile -Command $scriptText 2>&1
                $code = $LASTEXITCODE
            }
            finally { $ErrorActionPreference = $prev }
            if ($code -ne 0) {
                throw "命令块第 $n 行失败（退出码 $code）: $line`n$($out | Out-String)"
            }
            $executed++
        }
    }
}
finally { Pop-Location }

Write-Host "$($blocks.Count) 个命令块：逐行执行 $executed 条、只读校验 $readOnly 条、跳过纯递归块 $skipped 个"
exit 0
