@echo off
chcp 65001 >nul
title Melody - 沉浸式听歌

set "DIR=%~dp0"
set "EXE=%DIR%melody.exe"
if not exist "%EXE%" set "EXE=%DIR%..\target\release\melody.exe"

if not exist "%EXE%" (
    echo [ERROR] melody.exe not found.
    echo Please run: cargo build --release
    pause
    exit /b 1
)

echo Starting Melody...
start "" http://127.0.0.1:7788
"%EXE%"
pause
