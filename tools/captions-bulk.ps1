# GhostBox bulk helper (Windows).
#
# Runs on your PC instead of the Pi:
#   1. Captions pass (default): pulls tracks still missing captions, downloads each
#      once, transcribes with tinyasr-helper.exe and posts the segments back. While
#      the audio is already on disk it also measures loudness with the bundled
#      ffmpeg (ebur128) and posts the gain, so no extra download is needed for
#      tracks that need both.
#   2. Loudness cleanup pass: after the captions queue is empty, measures any
#      remaining tracks whose gain is still unknown.
#
#   .\captions-bulk.ps1 -Server http://192.168.1.140:10112 -Helper .\tinyasr-helper.exe -Models .\models
#   .\captions-bulk.ps1 -LoudnessOnly      (loudness pass only, e.g. run-loudness.cmd)
#   .\captions-bulk.ps1 -CaptionsOnly      (skip the trailing loudness cleanup)
param(
  [string]$Server = "http://192.168.1.140:10112",
  [string]$Helper = ".\tinyasr-helper.exe",
  [string]$Models = ".\models",
  [string]$Ffmpeg = ".\ffmpeg.exe",
  [int]$Threads = 4,
  [int]$Batch = 10,
  [int]$LoudBatch = 30,
  [switch]$LoudnessOnly,
  [switch]$SkipLoudness,
  [switch]$SkipCaptions,
  [switch]$CaptionsOnly
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Server = $Server.TrimEnd("/")
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not (Test-Path $Ffmpeg)) { $Ffmpeg = Join-Path $ScriptDir "ffmpeg.exe" }
$Ffmpeg = (Resolve-Path $Ffmpeg).Path

# Temporary downloads live in one folder and are removed after each file; leftovers
# from a crashed run are cleaned up at start.
$tmpDir = Join-Path $env:TEMP "ghostbox-captions"
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
Get-ChildItem $tmpDir -File -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue

function Get-Gain($path) {
  try {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Ffmpeg
    $psi.Arguments = "-hide_banner -nostats -i `"$path`" -af ebur128=peak=true -f null -"
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardOutput = $true
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $pr = [System.Diagnostics.Process]::Start($psi)
    $err = $pr.StandardError.ReadToEnd()
    $pr.WaitForExit()
    $i = $null
    foreach ($m in [regex]::Matches($err, "Integrated loudness:\s*\r?\n\s*I:\s*(-?[0-9\.]+)\s*LUFS")) {
      $i = [double]$m.Groups[1].Value
    }
    if ($null -eq $i -or $i -le -70) { return $null }
    $g = [Math]::Max(-15.0, [Math]::Min(15.0, -18.0 - $i))
    return [Math]::Round($g, 2)
  } catch { return $null }
}

function Send-RgBatch($batch) {
  if ($batch.Count -eq 0) { return }
  $body = @{ items = @($batch.ToArray()) } | ConvertTo-Json -Depth 4 -Compress
  $resp = Invoke-RestMethod -Uri "$Server/api/rgbatch" -Method Post -ContentType "application/json; charset=utf-8" -Body ([System.Text.Encoding]::UTF8.GetBytes($body))
  Write-Host "   loudness stored: $($resp.stored) ($($resp.left) left)"
  $batch.Clear()
}

# ---------- 1. Captions pass (with loudness measured on the same download) ----------
$done = 0
$rgDone = 0
if (-not $LoudnessOnly -and -not $SkipCaptions) {
  $Helper = (Resolve-Path $Helper).Path
  $Models = (Resolve-Path $Models).Path
  $env:CAPTIONS_MODELS_DIR = $Models
  $env:CAPTIONS_THREADS = "$Threads"
  $rgBatch = New-Object System.Collections.ArrayList
  $first = $true
  while ($true) {
    $pending = Invoke-RestMethod -Uri "$Server/api/captions/pending?limit=$Batch" -Method Get
    if (-not $pending.items -or $pending.items.Count -eq 0) {
      Write-Host "Nothing left to transcribe ($($pending.left) captions pending)."
      break
    }
    if ($first) {
      Write-Host "Captions pending: $($pending.left) - transcribing now (loudness is measured on the same downloads)."
      $first = $false
    } else {
      Write-Host "Captions pending: $($pending.left)"
    }
    foreach ($it in $pending.items) {
      $tmp = Join-Path $tmpDir ("cap-" + $it.id + ".audio")
      try {
        Write-Host "-> $($it.creator) - $($it.title)"
        & curl.exe -s -f -o $tmp "$Server/audio?id=$($it.id)"
        if ($LASTEXITCODE -ne 0) { Write-Host "   download failed, skipping"; continue }
        $env:CAPTIONS_TITLE = [string]$it.title
        $env:CAPTIONS_CREATOR = [string]$it.creator
        $env:CAPTIONS_SERIES = [string]$it.series
        $json = (& $Helper $tmp | Out-String).Trim()
        if ($LASTEXITCODE -ne 0 -or -not $json) { Write-Host "   helper failed, skipping"; continue }
        $body = '{"id":"' + $it.id + '","mtime":' + $it.mtime + ',"segments":' + $json + '}'
        $resp = Invoke-RestMethod -Uri "$Server/api/captions" -Method Post `
          -ContentType "application/json; charset=utf-8" `
          -Body ([System.Text.Encoding]::UTF8.GetBytes($body))
        if ($resp.ok) {
          $done++
          Write-Host "   stored $($resp.stored) segments ($($resp.left) left)"
        } else {
          Write-Host "   server said: $($resp.error)"
        }
        if (-not $SkipLoudness) {
          $g = Get-Gain $tmp
          [void]$rgBatch.Add(@{ id = [string]$it.id; gain = $g })
          $rgDone++
          if ($rgBatch.Count -ge 15) { Send-RgBatch $rgBatch }
        }
      } finally {
        Remove-Item $tmp -ErrorAction SilentlyContinue
      }
    }
  }
  if ($rgBatch.Count -gt 0) { Send-RgBatch $rgBatch }
  Write-Host "Captions pass done: transcribed $done file(s), measured loudness for $rgDone."
}

# ---------- 2. Loudness cleanup pass (tracks still missing a gain) ----------
if (-not $SkipLoudness -and -not $CaptionsOnly) {
  Write-Host "Checking for remaining tracks without a loudness gain..."
  $rgBatch = New-Object System.Collections.ArrayList
  while ($true) {
    $pend = Invoke-RestMethod -Uri "$Server/api/rg/pending?limit=$LoudBatch" -Method Get
    if (-not $pend.ids -or $pend.ids.Count -eq 0) {
      Write-Host "Loudness scan: nothing left ($($pend.left) pending)."
      break
    }
    Write-Host "Loudness pending: $($pend.left)"
    foreach ($id in $pend.ids) {
      $tmp = Join-Path $tmpDir ("rg-" + $id + ".audio")
      try {
        & curl.exe -s -f -o $tmp "$Server/audio?id=$id"
        if ($LASTEXITCODE -ne 0) { continue }
        $g = Get-Gain $tmp
        [void]$rgBatch.Add(@{ id = [string]$id; gain = $g })
      } finally {
        Remove-Item $tmp -ErrorAction SilentlyContinue
      }
      if ($rgBatch.Count -ge 20) { Send-RgBatch $rgBatch }
    }
  }
  if ($rgBatch.Count -gt 0) { Send-RgBatch $rgBatch }
}
Write-Host "Done. Transcribed $done file(s) this run."
