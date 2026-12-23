@echo off
chcp 65001 >nul
setlocal

if exist "G:\VSIDE\VC\Auxiliary\Build\vcvars64.bat" (
    call "G:\VSIDE\VC\Auxiliary\Build\vcvars64.bat"
) else if exist "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat" (
    call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
)

set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cd /d "%~dp0"

echo [轻印画布] 正在编译精简 Release 版本...
cargo build --release
if errorlevel 1 (
    echo [错误] 编译失败，请检查上面的报错信息。
    pause
    exit /b 1
)

echo.
echo [完成] 可执行文件已生成：%cd%\target\release\qingyin-print.exe
pause
