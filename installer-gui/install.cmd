@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
set "MIKASA_PATH=%CD%\payload"
if not defined MUI_DEV_BIN if exist "%CD%\renderer\mui-dev.exe" set "MUI_DEV_BIN=%CD%\renderer\mui-dev.exe"
"%MIKASA_PATH%\bin\astra.exe" native-services "%CD%\installer.mika" --timeout-seconds 3600
exit /b %ERRORLEVEL%
