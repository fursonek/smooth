@echo off
setlocal
pushd "%~dp0"
set "SMOOTH_EXE=%~dp0..\out\smooth.exe"
if not exist "%SMOOTH_EXE%" if exist "%~dp0..\target\release\smooth.exe" set "SMOOTH_EXE=%~dp0..\target\release\smooth.exe"
if not exist "%SMOOTH_EXE%" if exist "%~dp0..\target\fast\smooth.exe" set "SMOOTH_EXE=%~dp0..\target\fast\smooth.exe"
if not exist "%SMOOTH_EXE%" if exist "%~dp0..\target\debug\smooth.exe" set "SMOOTH_EXE=%~dp0..\target\debug\smooth.exe"
if not exist "%SMOOTH_EXE%" (
    echo Missing smooth.exe. Build the project first:
    echo cargo build --locked --release --bin smooth
    pause
    popd
    exit /b 1
)
python.exe -B -S workshop.py
if errorlevel 1 (
    pause
    popd
    exit /b 1
)
set "SMOOTH_HOME=%~dp0..\out\lab-main"
set "SMOOTH_TEST=1"
"%SMOOTH_EXE%" --try
popd
