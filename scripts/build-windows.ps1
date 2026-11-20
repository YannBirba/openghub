# Release build of Open G HUB on Windows (needs rustup; GPUI's shaders are
# compiled at runtime, so no Windows SDK is required). Run from the repository root:
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
$ErrorActionPreference = "Stop"
cargo build --release -p ogh-ui -p ogh-agent
$out = "dist\OpenGHUB"
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$out\locales" | Out-Null
Copy-Item target\release\ogh-ui.exe, target\release\ogh-agent.exe $out
Copy-Item assets\locales\*.json "$out\locales"
Copy-Item scripts\install-windows.ps1 $out
Copy-Item docs\windows-install.md "$out\README.txt"
Write-Host "Built in $out"
