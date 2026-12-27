@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo 正在采集天正的 arx/dll ...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0collect.ps1"
echo.
pause
