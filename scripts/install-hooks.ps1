$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$HookSrc = Join-Path $RootDir "scripts\post-commit.hook"
$gitDir = Join-Path $RootDir ".git"

if (-not (Test-Path -LiteralPath $gitDir)) {
    throw "No se encontro el directorio .git en $RootDir"
}

$hookContent = (Get-Content -LiteralPath $HookSrc -Raw -Encoding UTF8) -replace "`r`n", "`n"
$hooksDir = Join-Path $gitDir "hooks"
New-Item -ItemType Directory -Path $hooksDir -Force | Out-Null
$dst = Join-Path $hooksDir "post-commit"
[System.IO.File]::WriteAllText($dst, $hookContent, [System.Text.UTF8Encoding]::new($false))
Write-Output "Hook instalado en $dst"
