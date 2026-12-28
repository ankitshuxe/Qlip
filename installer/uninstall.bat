@echo off
title Qlip Uninstaller
powershell -NoProfile -ExecutionPolicy Bypass -Command "$dir = Join-Path $env:LOCALAPPDATA 'Programs\Qlip'; if (Test-Path $dir) { Remove-Item -Recurse -Force $dir; Write-Host 'Removed:' $dir -ForegroundColor Green } else { Write-Host 'Qlip folder not found.' -ForegroundColor Yellow }; $p = [Environment]::GetEnvironmentVariable('Path', 'User'); if ($p) { $new = (($p -split ';') | Where-Object { $_ -and ($_ -ne $dir) }) -join ';'; [Environment]::SetEnvironmentVariable('Path', $new, 'User'); Write-Host 'Removed Qlip from User PATH.' -ForegroundColor Green }"
echo.
pause
