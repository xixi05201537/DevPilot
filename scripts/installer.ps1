param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference='Stop'
$folderPath=(Resolve-Path -LiteralPath $Folder).Path
$stage=Join-Path $env:TEMP ('DevPilot-check-'+[guid]::NewGuid())
$hash=(Get-FileHash -LiteralPath "$folderPath\DevPilot.exe").Hash
[IO.File]::WriteAllText("$stage.txt",$hash)
$setup=Join-Path $folderPath 'DevPilot-Setup.exe'
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /codepage:65001 /nologo /target:winexe /platform:x64 /reference:Microsoft.CSharp.dll "/win32icon:$PSScriptRoot\..\src-tauri\icons\icon.ico" "/out:$setup" "/resource:$folderPath\DevPilot.exe,DevPilot.exe" "/resource:$folderPath\README.md,README.md" "/resource:$folderPath\Lucide-LICENSE.txt,Lucide-LICENSE.txt" "/resource:$stage.txt,digest" "$PSScriptRoot\Setup.cs"
if($LASTEXITCODE){throw 'Setup build failed'}
$check=Start-Process -FilePath $setup -ArgumentList @('--extract-test',('"'+$stage+'"')) -WindowStyle Hidden -Wait -PassThru
if($check.ExitCode -ne 0 -or (Get-FileHash -LiteralPath "$stage\DevPilot.exe").Hash -ne $hash){throw 'Setup check failed'}
Write-Output 'Installer extraction, update, rollback and hash verified'
Remove-Item -LiteralPath "$stage.txt"
foreach ($file in 'DevPilot.exe','DevPilot.exe.previous','README.md','Lucide-LICENSE.txt'){Remove-Item -LiteralPath (Join-Path $stage $file)}
Remove-Item -LiteralPath $stage
