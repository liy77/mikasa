# Dev-render the Mikasa / MocidaUI shell.
$ErrorActionPreference = "Stop"
$Repo = Resolve-Path (Join-Path $PSScriptRoot "..\..\..")
$Ui = Join-Path $PSScriptRoot "..\ui\remote-control.mika"
$Ui = Resolve-Path $Ui

Write-Host "Repo: $Repo"
Write-Host "UI:   $Ui"
Write-Host "Needs mikasa on PATH + mocida/mui-dev (see README)."
Set-Location $Repo
mikasa run $Ui
