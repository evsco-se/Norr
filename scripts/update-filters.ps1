# Download official snapshots without rewriting their UTF-8 bytes.
$ErrorActionPreference = 'Stop'
$directory = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\filters')).Path
$staged = @{}

try {
    foreach ($name in 'EasyList', 'EasyPrivacy') {
        $file = $name.ToLowerInvariant() + '.txt'
        $temp = Join-Path $directory ([System.IO.Path]::GetRandomFileName())
        $staged[$file] = $temp
        curl.exe --fail --silent --show-error --proto '=https' --location --max-time 60 --output $temp "https://easylist.to/easylist/$file"
        if ($LASTEXITCODE -ne 0) { throw "Download failed for $name" }

        $header = Get-Content -LiteralPath $temp -Encoding UTF8 -TotalCount 20
        if ((Get-Item -LiteralPath $temp).Length -lt 500000 -or
            $header[0] -notmatch '^\[Adblock Plus ' -or
            $header -notcontains "! Title: $name" -or
            $header -notcontains '! Licence: https://easylist.to/pages/licence.html') {
            throw "Unexpected response for $name. Check the upstream list and licence."
        }
        Write-Output "$name $($header -match '^! Version: ')"
    }

    # Leave existing snapshots intact if either download failed validation.
    foreach ($file in $staged.Keys) {
        Copy-Item -LiteralPath $staged[$file] -Destination (Join-Path $directory $file) -Force
    }
    Write-Output 'Review the new snapshots, then run .\build.cmd to test and rebuild both binaries.'
} finally {
    foreach ($temp in $staged.Values) {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
    }
}
