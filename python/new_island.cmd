@echo off
setlocal
python.exe -B -S "%~dp0new_island.py" %*
if errorlevel 1 (
    pause
    exit /b 1
)
