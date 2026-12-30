@echo off
python.exe -B -S "%~dp0workshop.py"
if errorlevel 1 (
    pause
    exit /b 1
)
if /i "%~1"=="--no-open" exit /b 0
start "" explorer.exe "%~dp0..\out\lab-main\preview"
