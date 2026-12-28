# Builds the distributable Qlip Windows ZIP package in dist/qlip-windows-x86_64.zip
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$releaseExe = Join-Path $repoRoot "target\release\qlip.exe"

if (-not (Test-Path $releaseExe)) {
    throw "Release binary not found at $releaseExe. Run 'cargo build --release' first."
}

$distDir = Join-Path $repoRoot "dist"
$pkgDir  = Join-Path $distDir "qlip-windows-x86_64"
$zipPath = Join-Path $distDir "qlip-windows-x86_64.zip"

if (Test-Path $pkgDir)  { Remove-Item -Recurse -Force $pkgDir }
if (Test-Path $zipPath) { Remove-Item -Force $zipPath }

New-Item -ItemType Directory -Force -Path $pkgDir | Out-Null

Copy-Item -Force $releaseExe                              (Join-Path $pkgDir "qlip.exe")
Copy-Item -Force (Join-Path $repoRoot "installer\install.ps1")   (Join-Path $pkgDir "install.ps1")
Copy-Item -Force (Join-Path $repoRoot "installer\install.bat")   (Join-Path $pkgDir "install.bat")
Copy-Item -Force (Join-Path $repoRoot "installer\uninstall.bat") (Join-Path $pkgDir "uninstall.bat")
Copy-Item -Force (Join-Path $repoRoot "installer\README.txt")    (Join-Path $pkgDir "README.txt")

Compress-Archive -Path "$pkgDir\*" -DestinationPath $zipPath -CompressionLevel Optimal
$sizeMb = [Math]::Round((Get-Item $zipPath).Length / 1MB, 2)
Write-Host "Built package: $zipPath ($sizeMb MB)" -ForegroundColor Green
