@echo off
title SLG Browser Client
echo ========================================
echo   SLG Browser Client - http://localhost:5173
echo ========================================
echo.
cd /d "%~dp0slg-map-platform\apps\client"
corepack pnpm dev