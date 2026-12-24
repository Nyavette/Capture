@echo off
setlocal
cd /d "%~dp0"
chcp 65001 >nul
python -B -X utf8 "main.py" once
set "result=%errorlevel%"
if not "%result%"=="0" echo Tests failed. See details above.
pause
exit /b %result%
