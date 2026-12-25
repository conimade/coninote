@echo off
setlocal
set PATH=%USERPROFILE%\.cargo\bin;%PATH%
cd /d "%~dp0"
cargo build --release -p coninote-win
if errorlevel 1 exit /b %errorlevel%
cargo test -p coninote-core -- --test-threads=1
if errorlevel 1 exit /b %errorlevel%
echo Built: %~dp0target\release\coninote.exe
