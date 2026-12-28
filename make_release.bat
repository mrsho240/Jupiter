@echo off
rem Builds Jupiter and packs everything a user needs into one zip.
cd /d "%~dp0"
if not exist LICENSE (
  echo LICENSE is missing. Add it on GitHub, run "git pull", then try again.
  exit /b 1
)
if not exist README.md (
  echo README.md is missing.
  exit /b 1
)
cargo build --release
if errorlevel 1 exit /b 1
if exist dist rmdir /s /q dist
mkdir dist\Jupiter
copy /y target\release\Jupiter.exe dist\Jupiter\Jupiter.exe || exit /b 1
copy /y README.md dist\Jupiter || exit /b 1
copy /y LICENSE dist\Jupiter || exit /b 1
copy /y THIRD_PARTY_LICENSES.txt dist\Jupiter || exit /b 1
powershell -NoProfile -Command "Compress-Archive -Path dist\Jupiter -DestinationPath dist\Jupiter-1.0.0-windows-x64.zip -Force"
if errorlevel 1 exit /b 1
echo.
echo Done: dist\Jupiter-1.0.0-windows-x64.zip
