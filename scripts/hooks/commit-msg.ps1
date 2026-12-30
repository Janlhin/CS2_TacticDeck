#requires -Version 7.4
<#
.SYNOPSIS
    commit-msg 钩子逻辑：校验提交信息符合 Conventional Commits。
.PARAMETER MsgFile
    Git 传入的提交信息文件路径（由薄壳以 "$1" 转发）。
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$MsgFile
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$bin = Join-Path $repo 'node_modules/@commitlint/cli/cli.js'
$cfg = Join-Path $repo 'config/commitlint.config.mjs'

if (-not (Test-Path -LiteralPath $bin)) {
    Write-Host '[FAIL]   未安装 commitlint（先运行 bun install）'
    exit 1
}

# 预检：去掉 git 注释行（# 开头）与空白后，消息体必须非空
$msgPath = (Resolve-Path -LiteralPath $MsgFile).Path
$raw = Get-Content -LiteralPath $msgPath -Raw
$effective = @($raw -split "`r?`n" | Where-Object { $_ -notmatch '^\s*#' -and $_.Trim() -ne '' }) -join "`n"
if ($effective.Trim() -eq '') {
    Write-Host '[FAIL]   提交信息为空（去注释与空白后无内容）'
    exit 1
}

# commitlint 从 CWD 向上寻找 git root，固定工作目录避免依赖调用方位置
Push-Location -LiteralPath $repo
try {
    & bun $bin --config $cfg --edit $msgPath
    $code = $LASTEXITCODE
}
finally { Pop-Location }
exit $code
