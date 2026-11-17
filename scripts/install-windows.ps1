# Installs Open G HUB for the current user (no administrator rights needed).
#   powershell -ExecutionPolicy Bypass -File install-windows.ps1
#   powershell -ExecutionPolicy Bypass -File install-windows.ps1 -Uninstall
param([switch]$Uninstall)
$ErrorActionPreference = "Stop"
$dest = Join-Path $env:LOCALAPPDATA "Programs\OpenGHUB"
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "Open G HUB.lnk"

if ($Uninstall) {
    Remove-Item -Force $shortcut -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $dest -ErrorAction SilentlyContinue
    Write-Host "Open G HUB removed. Your settings stay in $env:LOCALAPPDATA\OpenGHUB."
    exit 0
}

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
foreach ($exe in "ogh-ui.exe", "ogh-agent.exe") {
    if (-not (Test-Path (Join-Path $here $exe))) { throw "$exe not found next to this script" }
}
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item -Recurse -Force (Join-Path $here "*") $dest
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($shortcut)
$link.TargetPath = Join-Path $dest "ogh-ui.exe"
$link.WorkingDirectory = $dest
$link.Save()
Write-Host "Installed in $dest"
Write-Host "Start it from the Start menu: Open G HUB."
