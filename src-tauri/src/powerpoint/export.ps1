# Cued — render each PowerPoint slide (with its transition and animations)
# to its own MP4, using the PowerPoint installed on this PC.
#
# Run by Cued (powerpoint/mod.rs) with Windows PowerShell 5.1:
#   powershell -NoProfile -ExecutionPolicy Bypass -File export.ps1 `
#     -Src deck.pptx -OutDir folder -Height 1080 -Fps 30 -ClickGap 1.0 -Tail 0.5
#
# Prints one JSON object per line on stdout:
#   {"event":"start","slides":N}
#   {"event":"slide","index":i,"of":N,"title":"…","file":"…\slide-001.mp4"}
#   {"event":"done"}
# and exits non-zero with a message on stderr if anything fails.
#
# For slide i the script works on a private copy of the deck where every slide
# except i-1 and i is hidden. Slide i-1 is reduced to a still frame (no
# animations, no transition, advance after 0 s), so the video opens on the
# previous slide and plays slide i's real transition out of it, then slide i's
# animations. Click-triggered animations are changed to "after previous" with
# -ClickGap seconds between them so the video can play them unattended.
# The original file is never modified.

param(
  [Parameter(Mandatory = $true)][string]$Src,
  [Parameter(Mandatory = $true)][string]$OutDir,
  [int]$Height = 1080,
  [int]$Fps = 30,
  [double]$ClickGap = 1.0,
  [double]$Tail = 0.5
)

$ErrorActionPreference = 'Stop'
$msoTrue = -1; $msoFalse = 0
$ppEffectNone = 0
$msoAnimTriggerOnPageClick = 1; $msoAnimTriggerAfterPrevious = 3
$ppMediaTaskStatusDone = 3; $ppMediaTaskStatusFailed = 4

function Emit($obj) { [Console]::Out.WriteLine(($obj | ConvertTo-Json -Compress)); [Console]::Out.Flush() }

$Src = (Resolve-Path -LiteralPath $Src).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path

$pp = $null; $startedPowerPoint = $false
try { $pp = [Runtime.InteropServices.Marshal]::GetActiveObject('PowerPoint.Application') } catch { }
if ($null -eq $pp) {
  try { $pp = New-Object -ComObject PowerPoint.Application; $startedPowerPoint = $true }
  catch { [Console]::Error.WriteLine('Microsoft PowerPoint is not installed on this PC (needed to render slides with animations).'); exit 2 }
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("cued-ppt-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
$copy = Join-Path $work ('deck' + [IO.Path]::GetExtension($Src))
Copy-Item -LiteralPath $Src -Destination $copy

try {
  $probe = $pp.Presentations.Open($copy, $msoTrue, $msoFalse, $msoFalse)
  $count = $probe.Slides.Count
  $titles = @()
  for ($i = 1; $i -le $count; $i++) {
    $s = $probe.Slides.Item($i); $t = ''
    try { if ($s.Shapes.HasTitle -eq $msoTrue) { $t = $s.Shapes.Title.TextFrame.TextRange.Text } } catch { }
    $titles += ($t -replace '\s+', ' ').Trim()
  }
  $probe.Close()
  Emit @{ event = 'start'; slides = $count }

  for ($i = 1; $i -le $count; $i++) {
    $pres = $pp.Presentations.Open($copy, $msoFalse, $msoFalse, $msoFalse)
    for ($j = 1; $j -le $count; $j++) {
      $s = $pres.Slides.Item($j)
      $keep = ($j -eq $i) -or ($j -eq ($i - 1))
      $s.SlideShowTransition.Hidden = $(if ($keep) { $msoFalse } else { $msoTrue })
    }
    if ($i -gt 1) {
      # Previous slide: a still frame to transition out of.
      $prev = $pres.Slides.Item($i - 1)
      $seq = $prev.TimeLine.MainSequence
      for ($k = $seq.Count; $k -ge 1; $k--) { $seq.Item($k).Delete() }
      $prev.SlideShowTransition.EntryEffect = $ppEffectNone
      $prev.SlideShowTransition.AdvanceOnTime = $msoTrue
      $prev.SlideShowTransition.AdvanceTime = 0
    }
    $cur = $pres.Slides.Item($i)
    $seq = $cur.TimeLine.MainSequence
    for ($k = 1; $k -le $seq.Count; $k++) {
      $e = $seq.Item($k)
      if ($e.Timing.TriggerType -eq $msoAnimTriggerOnPageClick) {
        $e.Timing.TriggerType = $msoAnimTriggerAfterPrevious
        $e.Timing.TriggerDelayTime = $(if ($k -eq 1) { 0 } else { $ClickGap })
      }
    }
    $cur.SlideShowTransition.AdvanceOnTime = $msoTrue
    $cur.SlideShowTransition.AdvanceTime = $Tail

    $file = Join-Path $OutDir ('slide-{0:D3}.mp4' -f $i)
    if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force }
    # CreateVideo(FileName, UseTimingsAndNarrations, DefaultSlideDuration, VertResolution, FramesPerSecond, Quality)
    $pres.CreateVideo($file, $true, 1, $Height, $Fps, 85)
    while ($true) {
      Start-Sleep -Milliseconds 500
      $st = $pres.CreateVideoStatus
      if ($st -eq $ppMediaTaskStatusDone) { break }
      if ($st -eq $ppMediaTaskStatusFailed) { throw "PowerPoint could not render slide $i." }
    }
    $pres.Saved = $msoTrue
    $pres.Close()
    Emit @{ event = 'slide'; index = $i; of = $count; title = $titles[$i - 1]; file = $file }
  }
  Emit @{ event = 'done' }
}
catch {
  [Console]::Error.WriteLine($_.Exception.Message)
  exit 1
}
finally {
  if ($startedPowerPoint -and $pp.Presentations.Count -eq 0) { try { $pp.Quit() } catch { } }
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
