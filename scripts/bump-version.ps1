<#
.SYNOPSIS
    Incrementa la version workspace en Cargo.toml (fuente unica de verdad) y sincroniza
    el valor por defecto en packaging/bulk-uninstaller.iss y Cargo.lock.

.DESCRIPTION
    Reglas SemVer:
      - fix     : X.Y.Z -> X.Y.(Z+1)
      - feat    : X.Y.Z -> X.(Y+1).0
      - release : 0.Y.Z -> 1.0.0 | X.Y.Z (X>=1) -> X.(Y+1).0
#>

param(
    [Parameter(Mandatory = $false)]
    [ValidateSet("fix", "feat", "release")]
    [string]$Type = "fix"
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$CargoPath = Join-Path $RootDir "Cargo.toml"
$IssPath = Join-Path $RootDir "packaging\bulk-uninstaller.iss"
$LockPath = Join-Path $RootDir "Cargo.lock"

if (-not (Test-Path -LiteralPath $CargoPath)) {
    throw "No se encontro $CargoPath"
}

$cargoRaw = Get-Content -LiteralPath $CargoPath -Raw -Encoding UTF8
$verMatch = [regex]::Match($cargoRaw, '(?ms)(\[workspace\.package\][^\[]*?version\s*=\s*")([^"]+)(")')
if (-not $verMatch.Success) {
    throw "No se encontro [workspace.package] version en $CargoPath"
}

$currentFull = $verMatch.Groups[2].Value.Trim()
$baseVer = ($currentFull -split '-')[0]
$parts = $baseVer.Split('.')
if ($parts.Count -ne 3) {
    throw "Version invalida '$currentFull', se esperaba X.Y.Z"
}

$major = [int]$parts[0]
$minor = [int]$parts[1]
$patch = [int]$parts[2]

switch ($Type) {
    "fix" { $patch += 1 }
    "feat" {
        $minor += 1
        $patch = 0
    }
    "release" {
        if ($major -lt 1) {
            $major = 1
            $minor = 0
            $patch = 0
        } else {
            $minor += 1
            $patch = 0
        }
    }
}

$nextVer = "$major.$minor.$patch"
$cargoUpdated = [regex]::Replace(
    $cargoRaw,
    '(?ms)(\[workspace\.package\][^\[]*?version\s*=\s*")([^"]+)(")',
    ('${1}' + $nextVer + '${3}'),
    1
)
[System.IO.File]::WriteAllText($CargoPath, $cargoUpdated, [System.Text.UTF8Encoding]::new($false))

if (Test-Path -LiteralPath $IssPath) {
    $issRaw = Get-Content -LiteralPath $IssPath -Raw -Encoding UTF8
    $issUpdated = [regex]::Replace(
        $issRaw,
        '(?m)(#define\s+AppVersion\s+")([^"]+)(")',
        ('${1}' + $nextVer + '${3}'),
        1
    )
    [System.IO.File]::WriteAllText($IssPath, $issUpdated, [System.Text.UTF8Encoding]::new($false))
}

if (Test-Path -LiteralPath $LockPath) {
    $lockRaw = Get-Content -LiteralPath $LockPath -Raw -Encoding UTF8
    $lockUpdated = [regex]::Replace(
        $lockRaw,
        '(?ms)(name\s*=\s*"(?:bcu-core|bcu-ui|bcu-cli|bcu-automatizer)"\r?\nversion\s*=\s*")([^"]+)(")',
        ('${1}' + $nextVer + '${3}')
    )
    if ($lockUpdated -ne $lockRaw) {
        [System.IO.File]::WriteAllText($LockPath, $lockUpdated, [System.Text.UTF8Encoding]::new($false))
    }
}

Write-Output "VERSION_BUMPED from=$currentFull to=$nextVer type=$Type"
