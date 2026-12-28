@echo off
setlocal
powershell.exe -NoLogo -NoProfile -ExecutionPolicy RemoteSigned -File "%~dp0Start-SwarAI.ps1" %*
set "result=%ERRORLEVEL%"
if not "%result%"=="0" echo SwarAI exited with code %result%.
pause
exit /b %result%
