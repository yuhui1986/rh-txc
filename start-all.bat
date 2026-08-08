@echo off
title SLG All-in-One
echo ========================================
echo   SLG Map Platform - Starting All
echo ========================================
echo.
echo [1/3] Starting Server on ws://0.0.0.0:8080 ...
start "SLG Server" cmd /c "cd /d "%~dp0slg-map-platform" && cargo run -p server --bin server -- --map-dir target/runtime --listen-addr 0.0.0.0:8080"
timeout /t 5 /nobreak >nul

echo [2/3] Starting Client on http://localhost:5173 ...
start "SLG Client" cmd /c "cd /d "%~dp0slg-map-platform\apps\client" && corepack pnpm dev"
timeout /t 3 /nobreak >nul

echo [3/3] Starting Editor ...
start "SLG Editor" cmd /c "cd /d "%~dp0slg-map-platform\apps\editor" && corepack pnpm tauri dev"

echo.
echo All services started!
echo   Server:  ws://0.0.0.0:8080
echo   Client:  http://localhost:5173
echo   Editor:  Tauri window
echo.
pause