#requires -Version 5.1
# Provar inte verklig inloggning. Ingen verifiering begärs för ett existerande fönster.
param([uint32]$Fro = 1)
$ErrorActionPreference = 'Stop'
$prior = @($env:TEMP, $env:TMP, $env:NORR_PROFILE, $env:BLOOD_OFFLINE)
$env:BLOOD_OFFLINE = '1'
. (Join-Path $PSScriptRoot '..\..\miljo.ps1')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\target\hello'))
$dir = Join-Path $root ([guid]::NewGuid().ToString('N'))
$profileDir = Join-Path $dir 'provprofil'
New-Item -ItemType Directory -Path $profileDir | Out-Null
$exe = Join-Path $dir 'hello.exe'
try {
    $env:TEMP = $env:TMP = $dir
    $env:NORR_PROFILE = $profileDir
    $flags = @('-std=c++20', '-O1', '-g', '-fsanitize=address', '-DUNICODE', '-D_UNICODE', '-Wall', '-Wextra',
        '-Wno-missing-field-initializers', '-Wno-missing-designated-field-initializers', '-fno-exceptions', '-fno-rtti',
        '-Wl,/DELAYLOAD:bcrypt.dll', '-Wl,/DELAYLOAD:api-ms-win-core-winrt-l1-1-0.dll', '-Wl,/DELAYLOAD:api-ms-win-core-winrt-string-l1-1-0.dll')
    & clang++ @flags "$PSScriptRoot\hello.cpp" -luser32 -lole32 -luuid -lruntimeobject -lbcrypt -ldelayimp -o $exe
    if ($LASTEXITCODE) { throw 'Provet gick inte att bygga.' }
    $dll = Get-ChildItem (Join-Path $env:ProgramFiles 'LLVM\lib\clang') -Recurse -Filter 'clang_rt.asan_dynamic-x86_64.dll' | Select-Object -First 1
    if ($dll) { $env:Path = "$($dll.DirectoryName);$env:Path" }
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    & $exe $Fro
    if ($LASTEXITCODE) { throw "Fel i minnesprovet (kod $LASTEXITCODE)." }
} finally {
    $env:TEMP, $env:TMP, $env:NORR_PROFILE, $env:BLOOD_OFFLINE = $prior
    $actual = (Resolve-Path -LiteralPath $dir).Path
    if ([IO.Path]::GetDirectoryName($actual) -eq $root -and $actual -eq $dir) {
        Remove-Item -LiteralPath $actual -Recurse -Force
    }
}
