@echo off
setlocal EnableExtensions DisableDelayedExpansion
pushd "%~dp0" || exit /b 1
call :build
set "result=%errorlevel%"
popd
exit /b %result%

:build
rem Reuse a developer shell or select the latest Visual Studio x64 toolset.
if /i "%VSCMD_ARG_TGT_ARCH%"=="x64" if defined VCToolsInstallDir goto tools
set "installer=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer"
if not exist "%installer%\vswhere.exe" goto missing
set "vs="
for /f "usebackq delims=" %%I in (`"%installer%\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "vs=%%I"
if not defined vs goto missing
set "PATH=%installer%;%PATH%"
call "%vs%\VC\Auxiliary\Build\vcvars64.bat" || exit /b 1

:tools
set "bin=%VCToolsInstallDir%bin\Hostx64\x64"
if not exist "%bin%\link.exe" goto missing
set "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=%bin%\link.exe"
set "PATH=%bin%;%PATH%"

where /q rc.exe || goto missing
where /q cargo.exe || goto missing
rem Both crates must share this directory. The launcher checks its exact DLL.
set "CARGO_TARGET_DIR=%CD%\target"
cargo test --locked || exit /b 1
cargo build --locked --release || exit /b 1
cargo build --locked --release --manifest-path launcher\Cargo.toml --target-dir target || exit /b 1
cargo test --locked --release --manifest-path launcher\Cargo.toml --target-dir target || exit /b 1

if not exist "target\release\filters" mkdir "target\release\filters" || exit /b 1
for %%F in (LICENSE THIRD-PARTY.txt filters\NOTICE.md filters\CC-BY-SA-3.0.txt filters\MPL-2.0.txt) do (
    copy /y "%%F" "target\release\%%F" >nul || exit /b 1
)
exit /b 0

:missing
echo Norr requires Rust, Visual Studio C++ x64 tools and the Windows SDK. 1>&2
exit /b 1
