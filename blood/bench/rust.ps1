# Miljön för att bygga Rust-delarna. Punktladdas av andra skript.
# En egen Rust-installation i .tools går före den som finns i PATH.
. "$PSScriptRoot\..\miljo.ps1"
$rot = (Resolve-Path "$PSScriptRoot\..\..").Path
$egen = Get-ChildItem "$rot\.tools\rustup\toolchains" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
if ($egen) { $env:CARGO_HOME = "$rot\.tools\cargo"; $env:RUSTUP_HOME = "$rot\.tools\rustup"; $env:Path = "$($egen.FullName)\bin;$env:Path" }
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = "$($env:VCToolsInstallDir)bin\Hostx64\x64\link.exe"
