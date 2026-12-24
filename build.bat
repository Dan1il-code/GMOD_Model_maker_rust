@echo off
cd /d "%~dp0"
cargo build --release || (pause & exit /b 1)
copy /y target\release\gmod_model_maker.exe "GMOD Model maker.exe"
pause
