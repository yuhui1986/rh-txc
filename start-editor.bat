@echo off
title SLG Map Editor
echo ========================================
echo   SLG Map Editor (Tauri)
echo ========================================
echo.
cd /d "%~dp0slg-map-platform\apps\editor"
corepack pnpm tauri dev