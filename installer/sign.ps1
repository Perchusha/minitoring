# Writes dist\update.txt: what installed copies read to update themselves. The first line is for Windows,
# the second one for SteamOS. The private key is in the
# environment variable UPDATE_KEY, see tools\update-key.ps1.
param([Parameter(Mandatory)][string]$Version, [string]$Folder)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $Folder) { $Folder = "$root\dist" }
if (-not $env:UPDATE_KEY) { throw 'UPDATE_KEY is not set, so installed copies could not trust this release' }
$hex = { param($bytes) -join ($bytes | ForEach-Object { $_.ToString('x2') }) }
$key = [System.Security.Cryptography.CngKey]::Import([Convert]::FromBase64String($env:UPDATE_KEY.Trim()), [System.Security.Cryptography.CngKeyBlobFormat]::Pkcs8PrivateBlob)
$public = & $hex $key.Export([System.Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)[8..71]
if ($public -ne (Get-Content "$root\assets\update.pub" -Raw).Trim()) { throw 'UPDATE_KEY does not belong to assets\update.pub, installed copies would refuse this release' }
$signer = New-Object System.Security.Cryptography.ECDsaCng $key
# the name of the product is signed too, so that neither file can be passed off as the other
$line = {
    param($product, $file)
    $hash = (Get-FileHash "$Folder\$file" -Algorithm SHA256).Hash.ToLower()
    $text = [Text.Encoding]::ASCII.GetBytes("$product $Version $hash")
    "$Version $hash $(& $hex $signer.SignData($text, [System.Security.Cryptography.HashAlgorithmName]::SHA256))"
}
$windows = & $line 'Minitoring' "Minitoring-$Version-Windows-Setup.exe"
$steamos = & $line 'Minitoring-SteamOS' "Minitoring-$Version-SteamOS.tar.gz"
[IO.File]::WriteAllText("$Folder\update.txt", "$windows`nSteamOS $steamos`n")
"Signed Minitoring $Version"
