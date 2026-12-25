@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if not defined NSIS_MAKENSIS (
  if exist "D:\soft\NSIS\makensis.exe" (
    set "NSIS_MAKENSIS=D:\soft\NSIS\makensis.exe"
  ) else (
    set "NSIS_MAKENSIS=makensis"
  )
)
echo Building ConiNote Windows release...
cargo build --release -p coninote-win || exit /b 1
echo Running core tests...
cargo test -p coninote-core -- --test-threads=1 || exit /b 1
if not exist dist mkdir dist
echo Creating NSIS installer...
"%NSIS_MAKENSIS%" installer\coninote.nsi || exit /b 1
echo Installer created: dist\ConiNote-Setup-0.1.0.exe
endlocal
