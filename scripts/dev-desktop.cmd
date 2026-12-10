@echo off
setlocal
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0dev-desktop.ps1" %*
exit /b %errorlevel%
