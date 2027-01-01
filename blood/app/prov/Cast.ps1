#requires -Version 7.0
# Lokal TLS-mottagare med ett tillfälligt certifikat i minnet. Ingen DNS-sökning.
param([uint32]$Fro = 1)
$ErrorActionPreference = 'Stop'
$prior = @($env:TEMP, $env:TMP, $env:NORR_PROFILE, $env:BLOOD_OFFLINE)
$env:BLOOD_OFFLINE = '1'
. (Join-Path $PSScriptRoot '..\..\miljo.ps1')
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\target\cast'))
$dir = Join-Path $root ([guid]::NewGuid().ToString('N'))
$profileDir = Join-Path $dir 'provprofil'
New-Item -ItemType Directory -Path $profileDir | Out-Null
$exe = Join-Path $dir 'cast.exe'
try {
    $env:TEMP = $env:TMP = $dir
    $env:NORR_PROFILE = $profileDir
    $flags = @('-std=c++20', '-O1', '-g', '-fsanitize=address', '-DUNICODE', '-D_UNICODE', '-Wall', '-Wextra',
        '-Wno-missing-field-initializers', '-Wno-missing-designated-field-initializers', '-fno-exceptions', '-fno-rtti',
        '-Wl,/DELAYLOAD:ws2_32.dll', '-Wl,/DELAYLOAD:secur32.dll')
    & clang++ @flags "$PSScriptRoot\cast.cpp" -luser32 -lws2_32 -lsecur32 -ldelayimp -o $exe
    if ($LASTEXITCODE) { throw 'Provet gick inte att bygga.' }
    $dll = Get-ChildItem (Join-Path $env:ProgramFiles 'LLVM\lib\clang') -Recurse -Filter 'clang_rt.asan_dynamic-x86_64.dll' | Select-Object -First 1
    if ($dll) { $env:Path = "$($dll.DirectoryName);$env:Path" }
    [Console]::OutputEncoding = [Text.Encoding]::UTF8

    $server = @'
const tls = require("node:tls");
const {spawn} = require("node:child_process");
const pem = JSON.parse(require("node:fs").readFileSync(0, "utf8"));
let sni = false;
const server = tls.createServer(pem, socket => {
    if (socket.servername) sni = true;
    socket.on("error", () => {});
    socket.pipe(socket);
});
server.listen(0, "127.0.0.1", () => {
    const child = spawn(process.argv[1], [process.argv[2], String(server.address().port)],
                        {stdio: "inherit", windowsHide: true});
    child.once("exit", code => {
        server.close();
        process.exitCode = !sni && code === 0 ? 0 : 1;
    });
});
'@
    $rsa = [Security.Cryptography.RSA]::Create(2048)
    try {
        $request = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
            'CN=cast.invalid', $rsa, [Security.Cryptography.HashAlgorithmName]::SHA256,
            [Security.Cryptography.RSASignaturePadding]::Pkcs1)
        $now = [DateTimeOffset]::UtcNow
        $cert = $request.CreateSelfSigned($now.AddMinutes(-1), $now.AddMinutes(10))
        try {
            @{ cert = $cert.ExportCertificatePem(); key = $rsa.ExportPkcs8PrivateKeyPem() } |
                ConvertTo-Json -Compress | & node -e $server $exe $Fro
            if ($LASTEXITCODE) { throw "Fel i Cast-provet (kod $LASTEXITCODE)." }
        } finally { $cert.Dispose() }
    } finally { $rsa.Dispose() }
} finally {
    $env:TEMP, $env:TMP, $env:NORR_PROFILE, $env:BLOOD_OFFLINE = $prior
    $actual = (Resolve-Path -LiteralPath $dir).Path
    if ([IO.Path]::GetDirectoryName($actual) -eq $root -and $actual -eq $dir) {
        Remove-Item -LiteralPath $actual -Recurse -Force
    }
}
