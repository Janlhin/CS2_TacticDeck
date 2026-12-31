#requires -Version 7.4
<#
.SYNOPSIS
    现场生成浏览器冒烟用的占位录像轨（mp4，不入库）。

.DESCRIPTION
    独立 ffmpeg 进程逐路生成 testsrc2 着色测试片：不同色调 + 槽位/起点文字，
    便于在浏览器里核对 tick→时间映射、切主与 seek 行为。默认输出到
    $env:TEMP\tacticdeck-media；冒烟流程可通过 -OutputDir 指到仓库内临时目录，
    结束后由调用方清理。*.mp4 已在 .gitignore，不会进版本库。

    编码器优先探测软编 libx264（跨机可复现），探测不到再退回本机硬件编码器；
    最终选用的编码器与每路实测参数写进 media-manifest.json 并打印到控制台。

.PARAMETER OutputDir
    输出目录；缺省 $env:TEMP\tacticdeck-media。

.PARAMETER TrackCount
    路数，默认 3，允许 1..10。

.PARAMETER DurationSec
    每路时长（秒），默认 5。

.PARAMETER Width
    视频宽度（px），默认 320。

.PARAMETER Height
    视频高度（px），默认 180。

.PARAMETER Fps
    帧率，默认 30。

.PARAMETER TickRate
    清单 tickRate（tick/秒），默认 64。

.PARAMETER StartTickStep
    相邻两路 startTick 的间隔（tick），默认 160（@64 tick/s 即 2.5 秒）。

.EXAMPLE
    pwsh -NoLogo -NoProfile -File scripts/make-placeholder-video.ps1
    pwsh -NoLogo -NoProfile -File scripts/make-placeholder-video.ps1 -TrackCount 3 -OutputDir tests/harness/media
#>
[CmdletBinding()]
param(
    [string]$OutputDir = (Join-Path $env:TEMP 'tacticdeck-media'),
    [int]$TrackCount = 3,
    [double]$DurationSec = 5,
    [int]$Width = 320,
    [int]$Height = 180,
    [int]$Fps = 30,
    [int]$TickRate = 64,
    [int]$StartTickStep = 160
)

$ErrorActionPreference = 'Stop'

if ($TrackCount -lt 1 -or $TrackCount -gt 10) {
    throw 'TrackCount 必须在 1..10'
}
if ($DurationSec -le 0) {
    throw 'DurationSec 必须大于 0'
}
if ($Width -lt 160 -or $Height -lt 90) {
    throw 'Width/Height 过小（下限 160×90）'
}
if ($Fps -lt 1) {
    throw 'Fps 必须大于 0'
}
if ($TickRate -le 0) {
    throw 'TickRate 必须为正整数'
}

$ffmpeg = Get-Command ffmpeg -ErrorAction SilentlyContinue
if (-not $ffmpeg) {
    throw 'PATH 中找不到 ffmpeg，无法生成占位视频'
}
$ffprobe = Get-Command ffprobe -ErrorAction SilentlyContinue

# 探测可用编码器：软编优先，其次硬件 H.264，最后 mpeg4 兜底
$encoderList = (& ffmpeg -hide_banner -encoders 2>&1) -join "`n"
$preferredEncoders = @('libx264', 'h264_amf', 'h264_nvenc', 'h264_qsv', 'h264_vulkan', 'mpeg4')
$encoder = $null
foreach ($candidate in $preferredEncoders) {
    if ($encoderList -match [regex]::Escape($candidate)) {
        $encoder = $candidate
        break
    }
}
if (-not $encoder) {
    throw '本机 ffmpeg 未探测到可用的 H.264 / mpeg4 编码器'
}

New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

# 每路一套配色与色相角；testsrc2 本身带移动测试图案，色相旋转后各路可区分
$palette = @(
    @{ Color = 'E53935'; Hue = 0 },
    @{ Color = '1E88E5'; Hue = 210 },
    @{ Color = '43A047'; Hue = 120 },
    @{ Color = 'FDD835'; Hue = 60 },
    @{ Color = '8E24AA'; Hue = 280 },
    @{ Color = '00ACC1'; Hue = 180 },
    @{ Color = 'FB8C00'; Hue = 30 },
    @{ Color = '6D4C41'; Hue = 25 },
    @{ Color = '546E7A'; Hue = 200 },
    @{ Color = 'D81B62'; Hue = 330 }
)

$fontFile = 'C:\Windows\Fonts\arial.ttf'
$hasFont = Test-Path -LiteralPath $fontFile
$durationTicks = [int][Math]::Round($DurationSec * $TickRate)

$tracks = @()

for ($i = 0; $i -lt $TrackCount; $i += 1) {
    $slot = $i + 1
    $entry = $palette[$i]
    $videoName = "p$slot.mp4"
    $videoPath = Join-Path $OutputDir $videoName
    $startTick = $i * $StartTickStep
    $endTick = $startTick + $durationTicks

    $filter = "hue=h=$($entry.Hue)"
    if ($hasFont) {
        # drawtext 选项以冒号分隔；文字包在单引号里，冒号转义为 \:
        $label = "P$slot start $startTick"
        $filter += ",drawtext=fontfile='C\:/Windows/Fonts/arial.ttf':text='$label':fontcolor=white:fontsize=26:x=12:y=12:box=1:boxcolor=black@0.5"
    }

    # 关键帧间隔 = 1 秒：整段只有首帧关键帧时 Chrome 无法 seek 到中段，currentTime 会被弹回 0
    $gopFrames = $Fps
    $ffArgs = @(
        '-hide_banner', '-loglevel', 'error', '-y',
        '-f', 'lavfi', '-i', "testsrc2=size=${Width}x${Height}:rate=${Fps}:duration=${DurationSec}",
        '-vf', $filter,
        '-c:v', $encoder, '-pix_fmt', 'yuv420p', '-an', '-movflags', '+faststart'
    )
    if ($encoder -ne 'mpeg4') {
        # libx264 / NVENC / QSV / AMF 都认 -g（GOP 帧数）；sc_threshold=0 避免场景切换另拆关键帧
        $ffArgs += @('-g', "$gopFrames", '-sc_threshold', '0')
    }
    $ffArgs += $videoPath
    & ffmpeg @ffArgs
    if ($LASTEXITCODE -ne 0) {
        throw "ffmpeg 生成 P$slot 失败（退出码 $LASTEXITCODE）"
    }

    # 用 ffprobe 回读实测参数；探测不到时退回命令行参数值，不静默当成已知
    $actualWidth = $Width
    $actualHeight = $Height
    $actualCodec = $encoder
    $actualDuration = $DurationSec
    if ($ffprobe) {
        $probeJson = & ffprobe -v error -print_format json -show_streams -show_format $videoPath
        if ($LASTEXITCODE -eq 0) {
            $probe = $probeJson | ConvertFrom-Json
            $videoStream = $probe.streams | Where-Object { $_.codec_type -eq 'video' } | Select-Object -First 1
            if ($videoStream) {
                $actualWidth = [int]$videoStream.width
                $actualHeight = [int]$videoStream.height
                $actualCodec = [string]$videoStream.codec_name
            }
            if ($probe.format -and $probe.format.duration) {
                $actualDuration = [double]$probe.format.duration
            }
        }
    }

    $tracks += [pscustomobject]@{
        slot = $slot
        video = $videoName
        startTick = $startTick
        endTick = $endTick
        color = $entry.Color
        actualWidth = $actualWidth
        actualHeight = $actualHeight
        actualCodec = $actualCodec
        actualDurationSec = [Math]::Round($actualDuration, 3)
    }

    Write-Host ("[media] P{0}: {1} {2}x{3} {4}s codec={5} tick {6}..{7}" -f `
        $slot, $videoName, $actualWidth, $actualHeight, $actualDuration, $actualCodec, $startTick, $endTick)
}

$manifest = [pscustomobject]@{
    roundIndex = 0
    tickRate = $TickRate
    generator = [pscustomobject]@{
        encoder = $encoder
        width = $Width
        height = $Height
        fps = $Fps
        durationSec = $DurationSec
        fontLabeled = $hasFont
    }
    tracks = $tracks
}

$manifestPath = Join-Path $OutputDir 'media-manifest.json'
$manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $manifestPath -Encoding utf8

Write-Host "[media] 清单已写出: $manifestPath"
Write-Host "[media] 编码器=$encoder 分辨率=${Width}x${Height} 帧率=${Fps}fps 时长=${DurationSec}s/路 文字标记=$hasFont"
