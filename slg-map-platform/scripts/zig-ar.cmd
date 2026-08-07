@echo off
rem M4-T0: wasm32 archiver wrapper -> zig ar (llvm-ar).
"D:\AI\zig-x86_64-windows-0.16.0\zig-x86_64-windows-0.16.0\zig.exe" ar %*
exit /b %ERRORLEVEL%