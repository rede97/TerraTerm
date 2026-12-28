# SPDX-License-Identifier: GPL-3.0-or-later
# Run on the signing workstation, never in CI. Use -Backup to export a portable,
# separately password-protected PKCS#12 for offline storage.
[CmdletBinding()]
param(
    [Parameter(Mandatory, ParameterSetName='Sign')][string]$Apk,
    [Parameter(Mandatory, ParameterSetName='Backup')][string]$Backup
)
$ErrorActionPreference = 'Stop'
$homeDir = Join-Path $env:LOCALAPPDATA 'TerraTerm\signing'
$store = Join-Path $homeDir 'android-release.p12'
$protected = Get-Content -LiteralPath (Join-Path $homeDir 'password.dpapi') | ConvertTo-SecureString

if ($Backup) {
    if (Test-Path -LiteralPath $Backup) { throw 'Choose a new backup file.' }
    $password = Read-Host 'New offline backup password' -AsSecureString
    if ($password.Length -lt 12) { throw 'Use at least 12 characters.' }
    $confirm = Read-Host 'Confirm backup password' -AsSecureString
    $cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new(
        $store, $protected, [Security.Cryptography.X509Certificates.X509KeyStorageFlags]'Exportable, EphemeralKeySet')
    try {
        $data = $cert.Export([Security.Cryptography.X509Certificates.X509ContentType]::Pfx, $password)
        $copy = [Security.Cryptography.X509Certificates.X509Certificate2]::new(
            $data, $confirm, [Security.Cryptography.X509Certificates.X509KeyStorageFlags]::EphemeralKeySet)
        try {
            if (!$copy.HasPrivateKey -or $copy.Thumbprint -ne $cert.Thumbprint) { throw 'Backup does not match.' }
        } finally { $copy.Dispose() }
        $file = [IO.File]::Open($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Backup), 'CreateNew')
        try { $file.Write($data, 0, $data.Length) } finally { $file.Dispose() }
    } finally { $cert.Dispose() }
    return
}

$source = (Resolve-Path -LiteralPath $Apk).Path
$dir = Split-Path -Parent $source
$dest = Join-Path $dir 'terraterm-android.apk'
if (Test-Path -LiteralPath $dest) { throw 'Output already exists. Use a fresh directory for each release.' }
$tools = Join-Path $env:ANDROID_HOME 'build-tools\35.0.0'
$java = Join-Path $env:JAVA_HOME 'bin\java.exe'
$signer = Join-Path $tools 'lib\apksigner.jar'
$info = & "$tools\aapt2.exe" dump badging $source
if ($LASTEXITCODE -or $info[0] -notlike "package: name='io.github.rede97.terraterm' *" -or
    $info -contains 'application-debuggable' -or $info -notcontains "minSdkVersion:'29'") {
    throw 'Not a TerraTerm release APK.'
}
$info[0]
& "$tools\zipalign.exe" -c -P 16 4 $source
if ($LASTEXITCODE) { throw 'APK is not aligned.' }
try {
    $env:TERRATERM_STORE_PASSWORD = [Net.NetworkCredential]::new('', $protected).Password
    # PKCS#12 exports can rename the alias. Require a single signing key instead.
    & $java -jar $signer sign --ks $store --ks-pass env:TERRATERM_STORE_PASSWORD `
        --v4-signing-enabled false --out $dest $source
    if ($LASTEXITCODE) { throw 'APK signing failed.' }
} finally { Remove-Item Env:TERRATERM_STORE_PASSWORD }
& $java -jar $signer verify --verbose --print-certs $dest
if ($LASTEXITCODE) { throw 'APK signature verification failed.' }
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $dest).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$dest.sha256", "$hash  terraterm-android.apk`n", [Text.Encoding]::ASCII)
