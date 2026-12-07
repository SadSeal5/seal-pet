param(
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'

$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if ((Test-Path $cargoBin) -and ($env:PATH -notlike "*$cargoBin*")) {
    $env:PATH = "$cargoBin;$env:PATH"
}

if (-not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
    $vcvars = $null
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
        if ($vsPath) {
            $cand = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
            if (Test-Path $cand) { $vcvars = $cand }
        }
    }
    if (-not $vcvars) {
        $vcvars = Get-ChildItem "C:\Program Files\Microsoft Visual Studio", "C:\Program Files (x86)\Microsoft Visual Studio" -ErrorAction SilentlyContinue |
            ForEach-Object { Get-ChildItem $_.FullName -Recurse -Filter 'vcvars64.bat' -ErrorAction SilentlyContinue } |
            Select-Object -ExpandProperty FullName -First 1
    }
    if ($vcvars) {
        cmd /c "`"$vcvars`" > nul && set" | ForEach-Object {
            if ($_ -match '^([^=]+)=(.*)$') {
                [System.Environment]::SetEnvironmentVariable($matches[1], $matches[2])
            }
        }
    }
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$distDir = Join-Path $repoRoot 'dist'
$releaseDir = Join-Path $repoRoot 'target\release'
$nsiScript = Join-Path $PSScriptRoot 'installer.nsi'

Push-Location $repoRoot
try {
    $cargoArgs = @('build', '--locked', '--release', '--workspace')
    if ($Offline) {
        $cargoArgs = @('build', '--offline', '--locked', '--release', '--workspace')
    }
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & cargo @cargoArgs
    $cargoExit = $LASTEXITCODE
    $ErrorActionPreference = $prevPref
    if ($cargoExit -ne 0) {
        throw "cargo build failed with exit code $cargoExit"
    }

    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    $portableOut = Join-Path $distDir 'Fok-portable.exe'
    $notifyOut = Join-Path $distDir 'fok-notify.exe'

    Copy-Item -Force (Join-Path $releaseDir 'fok.exe') $portableOut
    Copy-Item -Force (Join-Path $releaseDir 'fok-notify.exe') $notifyOut

    $artifacts = @($portableOut, $notifyOut)

    $makensis = Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
    if (-not $makensis) {
        foreach ($cand in @(
            "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
            "${env:ProgramFiles}\NSIS\makensis.exe"
        )) {
            if ($cand -and (Test-Path $cand)) {
                $makensis = $cand
                break
            }
        }
    }

    if ($makensis) {
        $prevPref = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & $makensis $nsiScript
        $nsisExit = $LASTEXITCODE
        $ErrorActionPreference = $prevPref
        if ($nsisExit -ne 0) {
            throw "makensis failed with exit code $nsisExit"
        }
        $installerExe = Join-Path $distDir 'Fok-Setup-0.3.0.exe'
        if (Test-Path $installerExe) {
            $artifacts += $installerExe
        }
    } else {
        Write-Host '[info] makensis not found; skipping NSIS installer build.'
    }

    $hashLines = foreach ($artifact in $artifacts) {
        $hash = (Get-FileHash -Path $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        $name = Split-Path -Leaf $artifact
        "$hash  $name"
    }
    $sumsPath = Join-Path $distDir 'SHA256SUMS.txt'
    [System.IO.File]::WriteAllLines($sumsPath, $hashLines, (New-Object System.Text.UTF8Encoding $false))

    Write-Host "[ok] built release artifacts in $distDir"
} finally {
    Pop-Location
}
