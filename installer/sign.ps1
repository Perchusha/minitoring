# Writes dist\update.txt: what installed copies read to update themselves. The private key is in the
# environment variable UPDATE_KEY, see tools\update-key.ps1.
param([Parameter(Mandatory)][string]$Version, [string]$Folder)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $Folder) { $Folder = "$root\dist" }
if (-not $env:UPDATE_KEY) { throw 'UPDATE_KEY is not set, so installed copies could not trust this release' }
$hash = (Get-FileHash "$Folder\Minitoring-Setup-$Version.exe" -Algorithm SHA256).Hash.ToLower()
$hex = { param($bytes) -join ($bytes | ForEach-Object { $_.ToString('x2') }) }
$key = [System.Security.Cryptography.CngKey]::Import([Convert]::FromBase64String($env:UPDATE_KEY.Trim()), [System.Security.Cryptography.CngKeyBlobFormat]::Pkcs8PrivateBlob)
$public = & $hex $key.Export([System.Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)[8..71]
if ($public -ne (Get-Content "$root\assets\update.pub" -Raw).Trim()) { throw 'UPDATE_KEY does not belong to assets\update.pub, installed copies would refuse this release' }
$text = [Text.Encoding]::ASCII.GetBytes("Minitoring $Version $hash")
$signature = & $hex (New-Object System.Security.Cryptography.ECDsaCng $key).SignData($text, [System.Security.Cryptography.HashAlgorithmName]::SHA256)
[IO.File]::WriteAllText("$Folder\update.txt", "$Version $hash $signature`n")
"Signed Minitoring $Version"
