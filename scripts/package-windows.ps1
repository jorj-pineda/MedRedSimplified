# Puts the built app in a zip for Windows. Run `npm run tauri build -- --no-bundle` first.
# Usage: scripts/package-windows.ps1 <version> <output folder>
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = "Stop"

$name = "MedRed-Simplified-$Version-windows-x64"
$folder = Join-Path $Output $name
New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item "src-tauri/target/release/medred-simplified.exe" (Join-Path $folder "MedRed Simplified.exe")
# The app looks for these next to itself.
Copy-Item "src-tauri/target/release/pdfium.dll", "src-tauri/target/release/licenses.txt" $folder
Compress-Archive -Path $folder -DestinationPath "$folder.zip" -Force
Remove-Item -Recurse $folder
