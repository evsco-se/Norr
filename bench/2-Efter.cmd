@echo off
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Run-Benchmark.ps1" -Label after -Only Norr -NorrExe "%~dp0..\target\release\norr.exe"
pause
