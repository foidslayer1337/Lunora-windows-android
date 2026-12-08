@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0GitHubUpdates.ps1"
set "LUNORA_RESULT=%errorlevel%"
pause
exit /b %LUNORA_RESULT%
