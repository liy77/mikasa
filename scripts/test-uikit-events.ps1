# Explicit native GUI acceptance test: Mocida's own automation feeds the same
# HandleEvent path as physical input, with no OS pointer/focus/window changes.
param(
    [Parameter(Mandatory=$true)][string]$Mikasa,
    [Parameter(Mandatory=$true)][string]$Renderer,
    [ValidateSet('vm','owned','aot')][string]$Backend='vm'
)
$ErrorActionPreference='Stop'
$Mikasa=(Resolve-Path -LiteralPath $Mikasa).Path
$Renderer=(Resolve-Path -LiteralPath $Renderer).Path
$oldRenderer=$env:MUI_DEV_BIN; $oldScript=$env:MOCIDA_SCRIPT; $oldHidden=$env:MOCIDA_WINDOW_HIDDEN
$env:MUI_DEV_BIN=$Renderer
$title='Mikasa UIKit QA '+[guid]::NewGuid().ToString('N')
$case=Join-Path ([IO.Path]::GetTempPath()) $title.Replace(' ','-')
New-Item -ItemType Directory -Path $case | Out-Null
$fixture=Join-Path $PSScriptRoot '../examples/native/uikit_events.mika'
(Get-Content -LiteralPath $fixture -Raw).Replace('Mikasa UIKit event test',$title) | Set-Content -LiteralPath (Join-Path $case 'main.mika') -Encoding utf8
@('waitfor "Press me" 5000','wait 1200','click 100 40','wait 350','click 180 90','wait 350','click 255 140','wait 350') | Set-Content -LiteralPath (Join-Path $case 'events.txt') -Encoding ascii
$env:MOCIDA_SCRIPT=Join-Path $case 'events.txt'
$env:MOCIDA_WINDOW_HIDDEN='1'
$argsForCli=switch($Backend){'vm'{@('run','--backend','vm','main.mika')};'owned'{@('run','--backend','vm','--owned','main.mika')};'aot'{@('run','--services','main.mika')}}
$program=$null
try {
    $program=Start-Process -FilePath $Mikasa -ArgumentList $argsForCli -WorkingDirectory $case -RedirectStandardOutput (Join-Path $case 'out.txt') -RedirectStandardError (Join-Path $case 'err.txt') -WindowStyle Hidden -PassThru
    if(!$program.WaitForExit(45000)){throw 'Interactive test timed out'}
    $lines=@(Get-Content -LiteralPath (Join-Path $case 'out.txt'))
    if($program.ExitCode -ne 0 -or $lines.Count -ne 13 -or ($lines[0..6] | Where-Object {$_ -ne 'true'}) -or $lines[7] -ne '42' -or $lines[8] -ne '1' -or $lines[9] -ne '43' -or [int]$lines[10] -lt 70 -or [int]$lines[10] -gt 95 -or $lines[11] -ne '44' -or $lines[12] -ne '1') {throw "Unexpected event output: $($lines -join ', ')"}
    Write-Output "$Backend actual native Mocida events: button 42/1, slider 43/$($lines[10]), tab 44/1"
} finally {
    if($program -and !$program.HasExited){Stop-Process -InputObject $program}
    $env:MUI_DEV_BIN=$oldRenderer; $env:MOCIDA_SCRIPT=$oldScript; $env:MOCIDA_WINDOW_HIDDEN=$oldHidden
    Write-Output "Acceptance logs: $case"
}
