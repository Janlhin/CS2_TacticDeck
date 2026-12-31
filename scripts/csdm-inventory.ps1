#requires -Version 7.4
<#
.SYNOPSIS
  只读复核 CSDM 批次 A 移植清单：核对锁定提交、批次 A 文件一一对应与行数，并重新清点批次 B/C 规模。

.DESCRIPTION
  本脚本只读：不修改仓库、不执行任何 git 写操作（仅 `git rev-parse` 读取 HEAD）。
  行数口径：`(Get-Content -LiteralPath $path).Count`，与文档 `docs/csdm-reuse-plan.md` 中的数字一致。
  参考克隆缺失时（本机未按 docs/csdm-reuse-plan.md 第一步取源码）输出 SKIPPED 并以 0 退出，
  不阻塞与上游克隆无关的验收链路（C-09）；克隆存在时执行完整校验，校验失败仍以非 0 退出。

.PARAMETER RefDir
  上游参考克隆路径，默认 D:\Projects\_tmp\csdm-ref。

.PARAMETER RepoRoot
  本仓库根目录，默认脚本所在目录的上一级。

.EXAMPLE
  pwsh -NoLogo -NoProfile -File scripts/csdm-inventory.ps1
#>
param(
  [string]$RefDir = 'D:\Projects\_tmp\csdm-ref',
  [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
$TargetSha = 'b0d3258cfdb435eb6707ed8fee771774c450aa11'

function Get-LineCount([string]$Path) {
  if (-not (Test-Path -LiteralPath $Path)) { return $null }
  return (Get-Content -LiteralPath $Path).Count
}

# 批次 A：本仓库路径 ↔ 上游路径（一一对应）
$BatchA = @(
  @{ Ours = 'src/replay/csdm/types/sequence.ts';                     Upstream = 'src/common/types/sequence.ts' },
  @{ Ours = 'src/replay/csdm/types/sequence-player-options.ts';      Upstream = 'src/common/types/sequence-player-options.ts' },
  @{ Ours = 'src/replay/csdm/types/player-sequence-event.ts';        Upstream = 'src/common/types/player-sequence-event.ts' },
  @{ Ours = 'src/replay/csdm/types/perspective.ts';                   Upstream = 'src/common/types/perspective.ts' },
  @{ Ours = 'src/replay/csdm/types/kill.ts';                          Upstream = 'src/common/types/kill.ts' },
  @{ Ours = 'src/replay/csdm/types/match.ts';                         Upstream = 'src/common/types/match.ts' },
  @{ Ours = 'src/replay/csdm/types/match-player.ts';                  Upstream = 'src/common/types/match-player.ts' },
  @{ Ours = 'src/replay/csdm/types/video.ts';                         Upstream = 'src/common/types/video.ts' },
  @{ Ours = 'src/replay/csdm/types/video-container.ts';              Upstream = 'src/common/types/video-container.ts' },
  @{ Ours = 'src/replay/csdm/types/camera.ts';                       Upstream = 'src/common/types/camera.ts' },
  @{ Ours = 'src/replay/csdm/types/custom-camera-focus.ts';          Upstream = 'src/common/types/custom-camera-focus.ts' },
  @{ Ours = 'src/replay/csdm/types/player-camera-focus.ts';           Upstream = 'src/common/types/player-camera-focus.ts' },
  @{ Ours = 'src/replay/csdm/types/recording-system.ts';               Upstream = 'src/common/types/recording-system.ts' },
  @{ Ours = 'src/replay/csdm/types/recording-output.ts';             Upstream = 'src/common/types/recording-output.ts' },
  @{ Ours = 'src/replay/csdm/sequences/build-players-event-sequences.ts';  Upstream = 'src/common/video/sequences/build-players-event-sequences.ts' },
  @{ Ours = 'src/replay/csdm/sequences/build-players-rounds-sequences.ts'; Upstream = 'src/common/video/sequences/build-players-rounds-sequences.ts' },
  @{ Ours = 'src/replay/csdm/sequences/build-players-options.ts';     Upstream = 'src/common/video/sequences/build-players-options.ts' },
  @{ Ours = 'src/replay/csdm/sequences/sort-sequences-by-start-tick.ts'; Upstream = 'src/common/video/sort-sequences-by-start-tick.ts' },
  @{ Ours = 'src/replay/csdm/sequences/sort-sequences-by-number.ts';   Upstream = 'src/common/video/sequences/sort-sequences-by-number.ts' },
  @{ Ours = 'src/replay/csdm/sequences/get-next-sequence-number.ts';   Upstream = 'src/common/video/sequences/get-next-sequence-number.ts' }
)

# 本地新增、无一一对应上游文件的批次 A 配套
$BatchALocal = @(
  @{ Ours = 'src/replay/csdm/settings.ts';  Note = '上游 VideoSettings 子集 + default-settings 默认值，无独立对应文件' },
  @{ Ours = 'src/replay/csdm/adapter.ts';    Note = '本地适配层：Replay → CSDM Match/Kill/MatchPlayer，上游无对应文件' }
)

$failures = @()

# 1. 核对参考克隆与锁定提交（参考克隆缺失 → SKIPPED，0 退出；存在 → 完整校验）
if (-not (Test-Path -LiteralPath $RefDir)) {
  Write-Host "SKIPPED：上游参考克隆不存在：$RefDir"
  Write-Host '（批次 A 一一对应、HEAD 锁定与批次 B/C 清点需参考克隆；按 docs/csdm-reuse-plan.md 第一步取源码后重跑即可执行完整校验。）'
  exit 0
}
$head = (git -C $RefDir rev-parse HEAD).Trim()
if ($head -ne $TargetSha) {
  $failures += "HEAD 不匹配：期望 $TargetSha，实际 $head"
}
Write-Host "参考克隆：$RefDir"
Write-Host "HEAD：$head"
Write-Host "锁定提交：$TargetSha"
Write-Host ""

# 2. 批次 A 一一对应复核
Write-Host '== 批次 A：一一对应移植 =='
'{0,-62} {1,-58} {2,6} {3,6}' -f '本仓库路径', '上游路径', '本仓行', '上行'
foreach ($row in $BatchA) {
  $oursPath = Join-Path $RepoRoot ($row.Ours -replace '/', '\')
  $upPath = Join-Path $RefDir ($row.Upstream -replace '/', '\')
  $oursLines = Get-LineCount $oursPath
  $upLines = Get-LineCount $upPath
  if ($null -eq $oursLines) { $failures += "缺少本仓库文件：$($row.Ours)" }
  if ($null -eq $upLines) { $failures += "缺少上游文件：$($row.Upstream)" }
  '{0,-62} {1,-58} {2,6} {3,6}' -f $row.Ours, $row.Upstream, ($oursLines ?? '-'), ($upLines ?? '-')
}
Write-Host ''
Write-Host '== 批次 A：本地新增（无一一对应上游文件）=='
foreach ($row in $BatchALocal) {
  $oursPath = Join-Path $RepoRoot ($row.Ours -replace '/', '\')
  $oursLines = Get-LineCount $oursPath
  if ($null -eq $oursLines) { $failures += "缺少本仓库文件：$($row.Ours)" }
  '{0,-45} {1,6}  {2}' -f $row.Ours, ($oursLines ?? '-'), $row.Note
}
Write-Host ''

# 3. 批次 B/C 规模清点（上游克隆内统计，未搬运）
function Count-TsFiles([string]$RelativePath) {
  $full = Join-Path $RefDir ($RelativePath -replace '/', '\')
  if (-not (Test-Path -LiteralPath $full)) {
    return @{ Files = 0; Lines = 0; Missing = $true }
  }
  $files = Get-ChildItem -Recurse -File -LiteralPath $full | Where-Object { $_.Extension -in '.ts', '.tsx' }
  $lines = 0
  foreach ($f in $files) { $lines += (Get-Content -LiteralPath $f.FullName).Count }
  return @{ Files = $files.Count; Lines = $lines; Missing = $false }
}

Write-Host '== 批次 B：2D 板面（未搬运）=='
$viewer2d = Count-TsFiles 'src/ui/match/viewer-2d'
"src/ui/match/viewer-2d : {0} files / {1} lines" -f $viewer2d.Files, $viewer2d.Lines
foreach ($hook in @('src/ui/hooks/use-map-canvas.ts', 'src/ui/hooks/use-interactive-map-canvas.ts')) {
  $hookPath = Join-Path $RefDir ($hook -replace '/', '\')
  $hookLines = Get-LineCount $hookPath
  "{0} : 1 file / {1} lines" -f $hook, $hookLines
}
Write-Host ''

Write-Host '== 批次 C：热图（未搬运）=='
$heatmapUi = Count-TsFiles 'src/ui/components/heatmap'
"src/ui/components/heatmap : {0} files / {1} lines" -f $heatmapUi.Files, $heatmapUi.Lines
$heatmapNode = Count-TsFiles 'src/node/database/heatmap'
"src/node/database/heatmap : {0} files / {1} lines" -f $heatmapNode.Files, $heatmapNode.Lines
Write-Host ''

# 4. 不搬清单：确认这些路径没有被复制进本仓库
Write-Host '== 不搬清单：本仓库内不得出现对应目录 =='
$forbidden = @('cs2-server-plugin', 'csgo-server-plugin', 'src/node', 'src/preload', 'src/server')
foreach ($dir in $forbidden) {
  $repoPath = Join-Path $RepoRoot ($dir -replace '/', '\')
  if (Test-Path -LiteralPath $repoPath) { $failures += "禁止目录出现在本仓库：$dir" }
  "{0,-28} 本仓库存在：{1}" -f $dir, (Test-Path -LiteralPath $repoPath)
}
Write-Host ''

if ($failures.Count -gt 0) {
  Write-Host '复核失败：'
  foreach ($f in $failures) { Write-Host " - $f" }
  exit 1
}

Write-Host '复核通过：批次 A 文件齐备，HEAD 锁定一致，禁止目录未入库。'
exit 0
