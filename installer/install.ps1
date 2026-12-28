# Qlip Installer & System Checker (Windows)
# Checks for yt-dlp and ffmpeg, installs anything missing, installs qlip.exe, and adds it to User PATH.

param(
    [switch]$CheckOnly,
    [string]$InstallDir = "$env:LOCALAPPDATA\Programs\Qlip"
)

$ErrorActionPreference = "Continue"

function Write-Header($text) {
    Write-Host ""
    Write-Host "=== $text ===" -ForegroundColor Cyan
}

function Write-Ok($text)   { Write-Host "  [OK] $text" -ForegroundColor Green }
function Write-Warn($text) { Write-Host "  [!]  $text" -ForegroundColor Yellow }
function Write-Err($text)  { Write-Host "  [X]  $text" -ForegroundColor Red }

function Refresh-SessionPath {
    $machine = [Environment]::GetEnvironmentVariable("Path", "Machine")
    $user    = [Environment]::GetEnvironmentVariable("Path", "User")
    $env:Path = "$machine;$user"
}

function Find-YtDlp {
    $cmd = Get-Command yt-dlp -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $pyBase = Join-Path $env:APPDATA "Python"
    if (Test-Path $pyBase) {
        $found = Get-ChildItem -Path $pyBase -Filter "yt-dlp.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) { return $found.FullName }
    }

    $wingetLink = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Links\yt-dlp.exe"
    if (Test-Path $wingetLink) { return $wingetLink }

    return $null
}

function Find-Ffmpeg {
    $cmd = Get-Command ffmpeg -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $wingetPkgs = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
    if (Test-Path $wingetPkgs) {
        $found = Get-ChildItem -Path $wingetPkgs -Filter "ffmpeg.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) { return $found.FullName }
    }

    return $null
}

function Ensure-WinGet {
    return [bool](Get-Command winget -ErrorAction SilentlyContinue)
}

Write-Host ""
Write-Host "  =========================================" -ForegroundColor Cyan
Write-Host "     Qlip Setup & System Checker (v0.1.0)  " -ForegroundColor Cyan
Write-Host "  =========================================" -ForegroundColor Cyan

# --- Step 1: System Check ---
Write-Header "Step 1: Checking your system"

$hasWinget = Ensure-WinGet
if ($hasWinget) { Write-Ok "winget package manager found" }
else { Write-Warn "winget not found (will fall back to pip if needed)" }

$ytDlpPath  = Find-YtDlp
$ffmpegPath = Find-Ffmpeg

if ($ytDlpPath)  { Write-Ok "yt-dlp found: $ytDlpPath" }
else             { Write-Warn "yt-dlp is MISSING" }

if ($ffmpegPath) { Write-Ok "ffmpeg found: $ffmpegPath" }
else             { Write-Warn "ffmpeg is MISSING" }

if ($CheckOnly) {
    Write-Host ""
    if ($ytDlpPath -and $ffmpegPath) {
        Write-Ok "All required dependencies are installed!"
        exit 0
    } else {
        Write-Warn "One or more dependencies are missing."
        exit 1
    }
}

# --- Step 2: Install Missing Dependencies ---
if (-not $ytDlpPath -or -not $ffmpegPath) {
    Write-Header "Step 2: Installing missing dependencies"

    if (-not $ytDlpPath) {
        Write-Host "  Installing yt-dlp..." -ForegroundColor White
        if ($hasWinget) {
            winget install --id yt-dlp.yt-dlp -e --accept-source-agreements --accept-package-agreements
        } elseif (Get-Command pip -ErrorAction SilentlyContinue) {
            pip install -U yt-dlp
        } elseif (Get-Command python -ErrorAction SilentlyContinue) {
            python -m pip install -U yt-dlp
        } else {
            Write-Err "Could not install yt-dlp automatically (neither winget nor pip found)."
            Write-Host "    Please install manually: https://github.com/yt-dlp/yt-dlp#installation" -ForegroundColor Yellow
            exit 1
        }
        Refresh-SessionPath
        $ytDlpPath = Find-YtDlp
        if ($ytDlpPath) { Write-Ok "yt-dlp installed: $ytDlpPath" }
        else { Write-Err "yt-dlp installation could not be verified."; exit 1 }
    }

    if (-not $ffmpegPath) {
        Write-Host "  Installing ffmpeg..." -ForegroundColor White
        if ($hasWinget) {
            winget install --id Gyan.FFmpeg -e --accept-source-agreements --accept-package-agreements
        } else {
            Write-Err "Could not install ffmpeg automatically (winget not found)."
            Write-Host "    Please install manually: https://ffmpeg.org/download.html" -ForegroundColor Yellow
            exit 1
        }
        Refresh-SessionPath
        $ffmpegPath = Find-Ffmpeg
        if ($ffmpegPath) { Write-Ok "ffmpeg installed: $ffmpegPath" }
        else { Write-Warn "ffmpeg installed, but you may need to restart Command Prompt to detect it." }
    }
} else {
    Write-Header "Step 2: Dependencies ready (nothing to install)"
    Write-Ok "All required dependencies are already present."
}

# --- Step 3: Install qlip.exe ---
Write-Header "Step 3: Installing Qlip"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$sourceExe = Join-Path $scriptDir "qlip.exe"
if (-not (Test-Path $sourceExe)) {
    # Fallback for running directly from repo installer/ folder
    $repoExe = Join-Path (Split-Path -Parent $scriptDir) "target\release\qlip.exe"
    if (Test-Path $repoExe) { $sourceExe = $repoExe }
}

if (-not (Test-Path $sourceExe)) {
    Write-Err "qlip.exe not found next to install.ps1!"
    exit 1
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$destExe = Join-Path $InstallDir "qlip.exe"
Copy-Item -Force -Path $sourceExe -Destination $destExe
Write-Ok "Installed Qlip to $destExe"

# --- Step 4: Add to User PATH ---
Write-Header "Step 4: Adding Qlip to your PATH"

$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $userPath) { $userPath = "" }
$parts = $userPath -split ";" | Where-Object { $_ -ne "" }

if ($parts -contains $InstallDir) {
    Write-Ok "$InstallDir is already in your PATH"
} else {
    $newPath = ($parts + $InstallDir) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
    Write-Ok "Added $InstallDir to your User PATH"
}
Refresh-SessionPath

# --- Step 5: Verify ---
Write-Header "Step 5: Verifying installation"
& $destExe doctor

Write-Host ""
Write-Host "  =========================================" -ForegroundColor Green
Write-Host "     Qlip is installed and ready to use!   " -ForegroundColor Green
Write-Host "  =========================================" -ForegroundColor Green
Write-Host ""
Write-Host "  Open a NEW Command Prompt window and try:" -ForegroundColor White
Write-Host "    qlip                  (easy guided menu)" -ForegroundColor Gray
Write-Host "    qlip get <URL>        (download video/audio/live)" -ForegroundColor Gray
Write-Host "    qlip clip <URL> -r 0:10-0:30" -ForegroundColor Gray
Write-Host "    qlip thumb <URL>      (highest-quality thumbnail)" -ForegroundColor Gray
Write-Host "    qlip settings         (pick save folders & defaults)" -ForegroundColor Gray
Write-Host ""
