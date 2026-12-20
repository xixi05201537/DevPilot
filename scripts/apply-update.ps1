$ErrorActionPreference = 'Stop'
$target = $env:DP_TARGET
$next = $env:DP_NEXT
$backup = $target + '.previous'
$installed = $false
try {
    $parent = Get-Process -Id ([int]$env:DP_PARENT) -ErrorAction SilentlyContinue
    if ($parent -and !$parent.WaitForExit(30000)) { throw 'DevPilot is still running.' }
    if ((Get-FileHash -LiteralPath $next -Algorithm SHA256).Hash -ne $env:DP_HASH) { throw 'Invalid update checksum.' }
    [IO.File]::Replace($next, $target, $backup)
    $installed = $true
    Start-Process -FilePath $target -WorkingDirectory ([IO.Path]::GetDirectoryName($target))
} catch {
    $reason = $_.Exception.Message
    if ($installed) { [IO.File]::Replace($backup, $target, $next) }
    Add-Type -AssemblyName System.Windows.Forms
    [void][Windows.Forms.MessageBox]::Show($reason,'DevPilot update failed')
    exit 1
}
