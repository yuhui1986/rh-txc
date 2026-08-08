@echo off
title SLG Game Server
echo ========================================
echo   SLG Game Server - ws://0.0.0.0:8080
echo ========================================
echo.
cd /d "%~dp0slg-map-platform"
cargo run -p server --bin server -- --map-dir target/runtime --listen-addr 0.0.0.0:8080
pause