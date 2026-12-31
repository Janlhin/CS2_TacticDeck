#requires -Version 7.4
<#
.SYNOPSIS
    真实媒体浏览器冒烟：现场生成占位视频 → 构建静态包 → 零依赖静态服务 → puppeteer-core 实测。

.DESCRIPTION
    链路：
      1. 调 make-placeholder-video.ps1 在 tests/harness/media 现场生成占位 mp4（不入库，结束清理）；
      2. `vite build` 产出静态包（本机 Vite dev 的依赖预优化阶段会挂起，冒烟不走 dev server，
         环境记录见 docs/video-track-manifest.md「真实媒体冒烟」）；
      3. 把占位媒体拷进产物目录，由 scripts/preview-server.mjs 托管；
      4. 跑 scripts/media-smoke.mjs，用 puppeteer-core 连本机 Chrome 做解码 / 单挂载 / 切主 / seek 断言；
      5. 收尾：停掉静态服务，删除临时媒体目录（-KeepMedia 可保留供人工复查）。

    脚本退出码透传实测脚本：全部断言通过 0，任一失败 1。

.PARAMETER Port
    静态服务端口，默认 5174（避开 Tauri 固定的 5173）。

.PARAMETER TrackCount
    占位视频路数，默认 3。

.PARAMETER DurationSec
    每路时长（秒），默认 5。

.PARAMETER TimeoutMs
    单步浏览器断言超时（毫秒），默认 15000。

.PARAMETER ChromePath
    本机 Chrome 可执行文件路径；缺省走常见安装路径。

.PARAMETER KeepMedia
    保留 tests/harness/media 临时目录供人工复查；默认结束后删除。

.EXAMPLE
    pwsh -NoLogo -NoProfile -File scripts/media-smoke.ps1
#>
[CmdletBinding()]
param(
    [int]$Port = 5174,
    [int]$TrackCount = 3,
    [double]$DurationSec = 5,
    [int]$TimeoutMs = 15000,
    [string]$ChromePath = 'C:\Program Files\Google\Chrome\Application\chrome.exe',
    [switch]$KeepMedia
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$mediaDir = Join-Path $repo 'tests/harness/media'
$distDir = Join-Path $repo 'dist'
$distMediaDir = Join-Path $distDir 'tests/harness/media'
$serverLogOut = Join-Path $env:TEMP 'tacticdeck-preview-out.log'
$serverLogErr = Join-Path $env:TEMP 'tacticdeck-preview-err.log'

if (-not (Test-Path -LiteralPath $ChromePath)) {
    throw "找不到 Chrome: $ChromePath"
}
$bun = Get-Command bun -ErrorAction SilentlyContinue
if (-not $bun) {
    throw 'PATH 中找不到 bun'
}

function Wait-HttpReady([string]$Url, [int]$TimeoutMs) {
    $deadline = [Diagnostics.Stopwatch]::GetTimestamp() +
        [int64]([Math]::Ceiling($TimeoutMs * [Diagnostics.Stopwatch]::Frequency / 1000))
    while ([Diagnostics.Stopwatch]::GetTimestamp() -lt $deadline) {
        try {
            $response = Invoke-WebRequest -Uri $Url -UseBasicParsing -TimeoutSec 3
            if ($response.StatusCode -eq 200) { return $true }
        }
        catch {
            # 服务尚未就绪，继续轮询
        }
        Start-Sleep -Milliseconds 200
    }
    return $false
}

# 1. 现场生成占位视频（mp4 不入库；目录在收尾时清理）
Write-Host '[smoke] 生成占位媒体 ...'
& pwsh -NoLogo -NoProfile -File (Join-Path $repo 'scripts/make-placeholder-video.ps1') `
    -OutputDir $mediaDir -TrackCount $TrackCount -DurationSec $DurationSec
if ($LASTEXITCODE -ne 0) {
    throw "占位视频生成失败（退出码 $LASTEXITCODE）"
}

# C-11：按 PID 精确终止本脚本拉起的进程树（bun 包装进程会再派生子进程），
# 不再按命令行子串全机匹配——那会误杀并行会话里的同名静态服务。
function Stop-ProcessTree([int]$RootId) {
    if ($RootId -le 0) { return }
    $processes = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue)
    $killIds = [System.Collections.Generic.HashSet[int]]::new()
    [void]$killIds.Add($RootId)
    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($proc in $processes) {
            if ($null -ne $proc -and -not $killIds.Contains([int]$proc.ProcessId) -and $killIds.Contains([int]$proc.ParentProcessId)) {
                [void]$killIds.Add([int]$proc.ProcessId)
                $changed = $true
            }
        }
    }
    foreach ($id in $killIds) {
        Stop-Process -Id $id -Force -ErrorAction SilentlyContinue
    }
}

$serverProcess = $null
try {
    # 2. 构建冒烟静态包
    Write-Host '[smoke] 构建冒烟静态包 ...'
    $viteEntry = Join-Path $repo 'node_modules/vite/bin/vite.js'
    if (-not (Test-Path -LiteralPath $viteEntry)) {
        throw "找不到 Vite 入口: $viteEntry（先 bun install）"
    }
    & bun $viteEntry build -c 'tests/harness/vite.smoke.config.ts'
    if ($LASTEXITCODE -ne 0) {
        throw "vite build 失败（退出码 $LASTEXITCODE）"
    }

    # 3. 占位媒体拷进产物目录，供静态服务吐出
    New-Item -ItemType Directory -Force -Path $distMediaDir | Out-Null
    Copy-Item -Path (Join-Path $mediaDir '*') -Destination $distMediaDir -Recurse -Force

    # 4. 起零依赖静态服务
    Write-Host "[smoke] 启动静态服务（端口 $Port）..."
    $env:PREVIEW_ROOT = $distDir
    $env:PREVIEW_PORT = "$Port"
    $serverProcess = Start-Process -FilePath $bun.Source `
        -ArgumentList (Join-Path $repo 'scripts/preview-server.mjs') -PassThru `
        -RedirectStandardOutput $serverLogOut -RedirectStandardError $serverLogErr

    $pageUrl = "http://127.0.0.1:$Port/tests/harness/media-smoke.html"
    if (-not (Wait-HttpReady -Url $pageUrl -TimeoutMs 30000)) {
        Write-Host '--- preview stdout ---'
        if (Test-Path -LiteralPath $serverLogOut) { Get-Content -LiteralPath $serverLogOut -Raw | Write-Host }
        Write-Host '--- preview stderr ---'
        if (Test-Path -LiteralPath $serverLogErr) { Get-Content -LiteralPath $serverLogErr -Raw | Write-Host }
        throw "静态服务未在 30000 ms 内就绪: $pageUrl"
    }
    Write-Host "[smoke] 静态服务就绪: $pageUrl"

    # 5. puppeteer 实测
    $env:SMOKE_BASE_URL = "http://127.0.0.1:$Port"
    $env:SMOKE_CHROME = $ChromePath
    $env:SMOKE_TIMEOUT_MS = "$TimeoutMs"
    $env:SMOKE_MANIFEST_URL = "http://127.0.0.1:$Port/tests/harness/media/media-manifest.json"

    & bun (Join-Path $repo 'scripts/media-smoke.mjs')
    $smokeExit = $LASTEXITCODE
}
finally {
    # 按记录的 PID 精确终止本脚本拉起的静态服务进程树（含子进程），不影响其他会话
    if ($serverProcess) {
        Stop-ProcessTree -RootId $serverProcess.Id
    }
    if (-not $KeepMedia -and (Test-Path -LiteralPath $mediaDir)) {
        Remove-Item -LiteralPath $mediaDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if ($smokeExit -ne 0) {
    Write-Host "[smoke] 实测脚本退出码 $smokeExit"
    exit $smokeExit
}
Write-Host '[smoke] 全部实测断言通过'
exit 0
