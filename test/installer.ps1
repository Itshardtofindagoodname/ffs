# Installs ffs silently, checks that `ffs` works from a new shell, and uninstalls it again. For CI.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$before = [Environment]::GetEnvironmentVariable('Path', 'User')
Start-Process $Setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait
$folder = "$env:LOCALAPPDATA\Programs\ffs"
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($path -notlike "*$folder*") { throw "not on PATH: $path" }

$env:Path = "$([Environment]::GetEnvironmentVariable('Path', 'Machine'));$path"
if ((Get-Command ffs).Source -ne "$folder\ffs.com") { throw "ffs is $((Get-Command ffs).Source)" }
$env:FFS_CONFIG = "$env:RUNNER_TEMP\installer\ffs.toml"
$said = ffs theme nord
if ($LASTEXITCODE -or $said -notlike '*nord*') { throw "ffs theme said: $said" }
ffs theme nope 2>$null
if ($LASTEXITCODE -ne 1) { throw "wrong exit code: $LASTEXITCODE" }
$env:FFS_CONFIG = $null
$menu = (Get-ItemProperty 'HKCU:\Software\Classes\Directory\shell\ffs\command').'(default)'
if ($menu -ne "`"$folder\ffs.exe`" `"%V\.`"") { throw "the menu entry runs $menu" }
bash test/smoke.sh "$folder/ffs.exe"
if ($LASTEXITCODE) { throw 'the window test failed' }

# It updates itself while it runs, and opens again.
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6B1B0E0B-7C53-4C0E-9C0E-2F6C5A0F1D7A}_is1'
$ours = ffs --version
$latest = (Invoke-WebRequest https://github.com/Itshardtofindagoodname/ffs/releases/latest -UseBasicParsing).BaseResponse.RequestMessage.RequestUri.Segments[-1].TrimStart('v')
$old = Start-Process "$folder\ffs.exe" -PassThru
Start-Sleep 5
$env:FFS_VERSION = '0.0.1'
$said = ffs update
$env:FFS_VERSION = $null
if ($LASTEXITCODE -or "$said" -notlike "*$latest*") { throw "ffs update said: $said" }
$new = $null
for ($i = 0; $i -lt 90 -and -not $new; $i++) {
    Start-Sleep 1
    $new = Get-Process ffs -ErrorAction Ignore | Where-Object { $_.Id -ne $old.Id -and $_.MainWindowHandle -ne 0 }
}
if (-not $new) { throw 'the new ffs did not open' }
if (-not $old.HasExited) { throw 'the old ffs still runs' }
# An older installer leaves a newer ffs.exe alone, but writes its version here.
$installed = (Get-ItemProperty $key).DisplayVersion
if ($installed -ne $latest) { throw "installed $installed instead of $latest" }
"updated itself to $latest"
ffs quit
Start-Sleep 3
Start-Process "$folder\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
Start-Sleep 3

# This installer over the published ffs, which runs with a window and once like an AI agent starts it.
if (Test-Path "$folder\ffs.exe") { throw 'ffs.exe is in the way of the next test' }
& "$PSScriptRoot\..\install.ps1"
$said = ffs --version
if ($said -ne "ffs $latest") { throw "the published installer brought '$said'" }
$old = Start-Process "$folder\ffs.exe" -PassThru
$agent = Start-Process "$folder\ffs.exe" -ArgumentList 'mcp' -PassThru
Start-Sleep 5
$done = Start-Process $Setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
if ($done.ExitCode) { throw "the installer failed over a running ffs: $($done.ExitCode)" }
if (-not $old.HasExited) { throw 'the published ffs still runs' }
$said = ffs --version
if ($said -ne $ours) { throw "upgraded to '$said' instead of '$ours'" }
"upgraded $latest to $said while it ran"
[void](Start-Process "$folder\ffs.exe" -PassThru)
Start-Sleep 5

Start-Process "$folder\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
Start-Sleep 3
if (Test-Path "$folder\ffs.exe") { throw 'ffs.exe is still there' }
if (Test-Path 'HKCU:\Software\Classes\Directory\shell\ffs') { throw 'the menu entry is still there' }
$after = [Environment]::GetEnvironmentVariable('Path', 'User')
if ("$after".TrimEnd(';') -ne "$before".TrimEnd(';')) { throw "PATH was '$before' and is '$after'" }
'installed, ran and uninstalled'
