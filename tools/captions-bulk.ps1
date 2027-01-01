# GhostBox bulk helper (Windows).
#
# Does two jobs in one pass, both much faster on a PC than on the Pi:
#   1. Loudness (ReplayGain) pass: downloads tracks whose gain is unknown, measures
#      integrated loudness with the bundled ffmpeg (ebur128) and posts the gain back
#      so the ReplayGain toggle evens out the whole library.
#   2. Captions pass: downloads tracks still missing captions, transcribes them with
#      tinyasr-helper.exe locally and posts the segments back.
#
#   .\captions-bulk.ps1 -Server http://192.168.1.140:10112 -Helper .\tinyasr-helper.exe -Models .\models
#   .\captions-bulk.ps1 -LoudnessOnly
#   .\captions-bulk.ps1 -SkipLoudness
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
  [switch]$SkipCaptions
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

# ---------- 1. Loudness pass ----------
$rgDone = 0
if (-not $SkipLoudness) {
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
      if ($rgBatch.Count -ge 20) {
        $body = @{ items = $rgBatch } | ConvertTo-Json -Depth 4 -Compress
        $resp = Invoke-RestMethod -Uri "$Server/api/rgbatch" -Method Post -ContentType "application/json; charset=utf-8" -Body ([System.Text.Encoding]::UTF8.GetBytes($body))
        $rgDone += $resp.stored
        $rgBatch.Clear()
        Write-Host "   loudness stored: $($resp.stored) ($($resp.left) left)"
      }
    }
  }
  if ($rgBatch.Count -gt 0) {
    $body = @{ items = $rgBatch } | ConvertTo-Json -Depth 4 -Compress
    $resp = Invoke-RestMethod -Uri "$Server/api/rgbatch" -Method Post -ContentType "application/json; charset=utf-8" -Body ([System.Text.Encoding]::UTF8.GetBytes($body))
    $rgDone += $resp.stored
    Write-Host "   loudness stored: $($resp.stored) ($($resp.left) left)"
  }
}
Write-Host "Loudness pass done: $rgDone file(s)."
if ($LoudnessOnly -or $SkipCaptions) { exit 0 }

# ---------- 2. Captions pass ----------
$Helper = (Resolve-Path $Helper).Path
$Models = (Resolve-Path $Models).Path
$env:CAPTIONS_MODELS_DIR = $Models
$env:CAPTIONS_THREADS = "$Threads"
$done = 0
while ($true) {
  $pending = Invoke-RestMethod -Uri "$Server/api/captions/pending?limit=$Batch" -Method Get
  if (-not $pending.items -or $pending.items.Count -eq 0) {
    Write-Host "Nothing left to transcribe ($($pending.left) pending)."
    break
  }
  Write-Host "Pending: $($pending.left)"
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
    } finally {
      Remove-Item $tmp -ErrorAction SilentlyContinue
    }
  }
}
Write-Host "Done. Transcribed $done file(s) this run."
