# GhostBox / Goonbox bulk captions runner (Windows).
#
# Pulls files that still need captions from the server, downloads each one,
# runs tinyasr-helper.exe on it locally and posts the segments back. Faster than
# the Pi for a whole-library pass.
#
#   .\captions-bulk.ps1 -Server http://192.168.1.140:10112 -Helper .\tinyasr-helper.exe -Models .\models
#
# Models folder needs en-es-it-pt.tzf (or another .tzf), silero_vad.onnx and
# optionally tinypar.tpar (gunzipped from the tinyasr repo's models/ folder).
param(
  [string]$Server = "http://192.168.1.140:10112",
  [string]$Helper = ".\tinyasr-helper.exe",
  [string]$Models = ".\models",
  [int]$Threads = 4,
  [int]$Batch = 10
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Server = $Server.TrimEnd("/")
$Helper = (Resolve-Path $Helper).Path
$Models = (Resolve-Path $Models).Path
$env:CAPTIONS_MODELS_DIR = $Models
$env:CAPTIONS_THREADS = "$Threads"

# Temporary downloads live in one folder and are removed after each file; leftovers
# from a crashed run are cleaned up at start.
$tmpDir = Join-Path $env:TEMP "goonbox-captions"
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
Get-ChildItem $tmpDir -File -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue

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
