@echo off
rem M4-T0: wasm32 ranlib wrapper -> zig ranlib.
"D:\AI\zig-x86_64-windows-0.16.0\zig-x86_64-windows-0.16.0\zig.exe" ranlib %*
exit /b %ERRORLEVEL%