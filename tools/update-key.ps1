# Makes the key pair that releases are signed with. Run it once, or when the key has to be replaced:
#   .\tools\update-key.ps1 <file outside the repository for the private key>
# The public half goes to assets\update.pub and into the programs. The private half has to become the
# secret UPDATE_KEY of the repository on GitHub, and it needs a safe copy: without it, installed copies
# can never be updated again.
param([Parameter(Mandatory)][string]$PrivateKeyFile)
$ErrorActionPreference = 'Stop'
if (Test-Path $PrivateKeyFile) { throw "$PrivateKeyFile exists already" }
$options = New-Object System.Security.Cryptography.CngKeyCreationParameters
$options.ExportPolicy = 'AllowPlaintextExport'
$key = [System.Security.Cryptography.CngKey]::Create([System.Security.Cryptography.CngAlgorithm]::ECDsaP256, [NullString]::Value, $options) # no name: it is not kept in Windows
# the public blob is 4 bytes of a mark, 4 bytes of the length, then X and Y
$public = $key.Export([System.Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)[8..71]
[IO.File]::WriteAllText($PrivateKeyFile, [Convert]::ToBase64String($key.Export([System.Security.Cryptography.CngKeyBlobFormat]::Pkcs8PrivateBlob)))
[IO.File]::WriteAllText("$PSScriptRoot\..\assets\update.pub", (-join ($public | ForEach-Object { $_.ToString('x2') })) + "`n")
"The private key is in $PrivateKeyFile"
