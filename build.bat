@echo off
setlocal
cd /d "%~dp0"

set "ARCH=%~1"
if not defined ARCH set "ARCH=all"
set "CARGO_TARGET_DIR=%~dp0target"
set "RUSTFLAGS="

where cargo >nul 2>nul
if errorlevel 1 (
    echo [LOI] Chua cai Rust. Cai tai https://rustup.rs
    goto fail
)

if /i "%ARCH%"=="x86" goto x86
if /i "%ARCH%"=="x64" goto x64
if /i not "%ARCH%"=="all" (
    echo Cach dung: build.bat [x86^|x64^|all]
    goto fail
)

:x86
call :build x86 i686-pc-windows-msvc
if errorlevel 1 goto fail
if /i "%ARCH%"=="x86" goto done

:x64
call :build x64 x86_64-pc-windows-msvc
if errorlevel 1 goto fail

:done
echo.
echo Xong. Ket qua trong thu muc dist
pause
exit /b 0

:fail
echo.
echo Build that bai.
pause
exit /b 1

:build
echo.
echo === Build %1 ===
rustup target add %2
if errorlevel 1 exit /b 1
cargo build --release --locked --target %2
if errorlevel 1 exit /b 1
if not exist "dist\%1" mkdir "dist\%1"
if not exist "dist\include" mkdir "dist\include"
copy /y "target\%2\release\gdown.lib" "dist\%1\" >nul
if errorlevel 1 exit /b 1
copy /y "include\GDriveDownloader.h" "dist\include\" >nul
if errorlevel 1 exit /b 1
exit /b 0
