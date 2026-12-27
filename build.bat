@echo off
cd /d "%~dp0"
cargo build --release
if errorlevel 1 (pause & exit /b 1)
copy /y target\release\Bromin-Rust.exe Bromin-Rust.exe >nul
echo Selesai: Bromin-Rust.exe
pause
