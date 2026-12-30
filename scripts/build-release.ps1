$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path "$PSScriptRoot\.."

Write-Host "Building MemClean in Release Mode..." -ForegroundColor Cyan
Push-Location $repoRoot
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE"
    }

    $targetDir = Join-Path $repoRoot "dist"
    if (-not (Test-Path $targetDir)) {
        New-Item -ItemType Directory -Path $targetDir | Out-Null
    }

    # Copy portable executable from workspace release target
    $releaseBin = Join-Path $repoRoot "target\release\memclean.exe"
    Copy-Item $releaseBin -Destination (Join-Path $targetDir "memclean.exe") -Force
    Write-Host "Portable binary ready at dist\memclean.exe" -ForegroundColor Green

    # Compile installer if ISCC (Inno Setup) is present
    $isccPath = (Get-Command iscc.exe -ErrorAction SilentlyContinue).Source
    if (-not $isccPath) {
        $candidates = @(
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
            "${env:ProgramFiles}\Inno Setup 6\ISCC.exe"
        )
        foreach ($cand in $candidates) {
            if (Test-Path $cand) {
                $isccPath = $cand
                break
            }
        }
    }

    if ($isccPath) {
        Write-Host "Compiling Installer with Inno Setup ($isccPath)..." -ForegroundColor Cyan
        & $isccPath (Join-Path $repoRoot "installer\setup.iss")
        if ($LASTEXITCODE -ne 0) {
            throw "Inno Setup compilation failed with exit code $LASTEXITCODE"
        }
        Write-Host "Installer generated at dist\MemClean_Setup.exe" -ForegroundColor Green
    } else {
        Write-Host "Inno Setup compiler (ISCC.exe) not found. Portable binary compiled successfully." -ForegroundColor Yellow
    }
} finally {
    Pop-Location
}
