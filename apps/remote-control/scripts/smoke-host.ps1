# Smoke-test host over HTTP + WebSocket without the GUI.
$ErrorActionPreference = "Stop"
$base = if ($env:RC_BASE) { $env:RC_BASE } else { "http://127.0.0.1:7788" }

Write-Host "GET $base/health"
$health = Invoke-RestMethod -Uri "$base/health" -Method GET
$health | ConvertTo-Json

$body = @{ path = "C:\Users\Public" } | ConvertTo-Json
Write-Host "POST $base/v1/fs/list"
try {
  $list = Invoke-RestMethod -Uri "$base/v1/fs/list" -Method POST -Body $body -ContentType "application/json"
  $list | ConvertTo-Json -Depth 4
} catch {
  Write-Host $_.Exception.Message
}
