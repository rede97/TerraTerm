# SPDX-License-Identifier: GPL-3.0-or-later
param([string]$Installer = "$PSScriptRoot\terraterm-setup-x64.exe")

$ErrorActionPreference = 'Stop'
$registration = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TerraTerm_is1'
if (Test-Path $registration) { throw 'Run in a profile without an existing TerraTerm installation' }
$instance = 'terra-ci-' + [Guid]::NewGuid().ToString('N')
$dir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "TerraTerm test $instance"
$keys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run', 'HKCU:\Software\ReConsole\Startup'
$entry = "ReConsole-$instance"
$silent = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART')
$setup = Start-Process $Installer -ArgumentList ($silent + "/DIR=`"$dir`"") -Wait -PassThru
if ($setup.ExitCode) { throw "Standard user installation failed ($($setup.ExitCode))" }
try {
    $launcher = Join-Path $dir 'luncher.exe'
    & $launcher --service $instance install | Out-Host
    if ($LASTEXITCODE) { throw "Startup registration failed ($LASTEXITCODE)" }
    $expected = '"{0}" --service {1} logon' -f $launcher, $instance
    foreach ($key in $keys) {
        if ((Get-Item $key).GetValue($entry) -ne $expected) { throw "Incorrect registration in $key" }
    }
} finally {
    $remove = Start-Process "$dir\unins000.exe" -ArgumentList $silent -Wait -PassThru
    if ($remove.ExitCode -or (Test-Path $registration)) { throw 'Standard user uninstall failed' }
}
foreach ($key in $keys) {
    if ((Test-Path $key) -and $null -ne (Get-Item $key).GetValue($entry)) {
        throw "Uninstall left a startup entry in $key"
    }
}
Write-Output 'Verified standard user startup registration and removal.'
