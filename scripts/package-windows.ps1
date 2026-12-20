param([string]$Folder='release/windows')
$ErrorActionPreference='Stop'
$version=(Get-Content -Raw package.json | ConvertFrom-Json).version
$exe=Get-Item -LiteralPath src-tauri/target/release/devpilot.exe
if ($exe.VersionInfo.ProductVersion -notlike "$version*") {throw 'Unexpected DevPilot version'}
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe.FullName)).Contains('DP_TEST_ROOT')) {throw 'Test executable cannot be distributed'}
New-Item -ItemType Directory -Force -Path $Folder | Out-Null
Copy-Item -LiteralPath $exe.FullName -Destination "$Folder/DevPilot.exe"
Copy-Item -LiteralPath README.md -Destination $Folder
Copy-Item -LiteralPath node_modules/lucide-static/LICENSE -Destination "$Folder/Lucide-LICENSE.txt"
Compress-Archive -LiteralPath @("$Folder/DevPilot.exe","$Folder/README.md","$Folder/Lucide-LICENSE.txt") -DestinationPath "$Folder/DevPilot-Windows-x64.zip" -Force
& "$PSScriptRoot/installer.ps1" -Folder $Folder
