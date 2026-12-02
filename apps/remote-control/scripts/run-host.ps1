# Start the Remote Control host daemon (WebSocket loopback MVP).
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$HostDir = Join-Path $Root "host"

Set-Location $HostDir
if (-not (Test-Path "node_modules")) {
  Write-Host "Installing host deps…"
  npm install
}
npm start
