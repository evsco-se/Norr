#requires -Version 5.1
# Run from a full clone. Check the index and all local refs without contacting a remote.
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Join-Path $PSScriptRoot '..')
try {
    $scanner = (Get-Command gitleaks -CommandType Application -ErrorAction Stop).Source
    $shallow = git rev-parse --is-shallow-repository
    if ($LASTEXITCODE -ne 0 -or $shallow -ne 'false') { throw 'A full Git repository is required.' }

    # Force-added profiles, keys or build artifacts must also stop the handoff.
    $blocked = @(git ls-files --cached --ignored --exclude-from=.gitignore)
    if ($LASTEXITCODE -ne 0) { throw 'Could not inspect tracked files.' }
    if ($blocked.Count) { throw "$($blocked.Count) tracked file(s) match .gitignore. Review git ls-files -ci --exclude-from=.gitignore." }

    & $scanner git --staged --redact=100 --no-banner .
    if ($LASTEXITCODE -ne 0) { throw 'Staged changes did not pass the secret scan.' }
    $refs = @(git for-each-ref --format='%(refname)')
    if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate Git refs.' }
    if ($refs.Count) {
        & $scanner git --log-opts=--all --redact=100 --no-banner .
        if ($LASTEXITCODE -ne 0) { throw 'Git history did not pass the secret scan.' }
    }
    Write-Output 'Local transfer checks passed. Review the destination, file list and commit identity before sharing.'
} finally {
    Pop-Location
}
