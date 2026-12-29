# Tests, builds and packs everything into dist\Minitoring-<version>-Windows-Setup.exe
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$cargo = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { "$env:USERPROFILE\.cargo\bin\cargo.exe" }
$iscc = @((Get-Command iscc -ErrorAction SilentlyContinue).Source, "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
    Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 is not installed: https://jrsoftware.org/isdl.php' }
Push-Location $root
try {
    $version = ((& $cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).packages | Where-Object name -eq 'minitoring').version
    # keeps the builder's user name out of the programs
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$root=minitoring" -join [char]0x1f
    & $cargo test -q --workspace --locked; if ($LASTEXITCODE) { throw 'tests failed' }
    & $cargo build --release --workspace --locked; if ($LASTEXITCODE) { throw 'build failed' }
    & $iscc /Qp "/DVersion=$version" installer\minitoring.iss; if ($LASTEXITCODE) { throw 'installer failed' }
    Get-Item "dist\Minitoring-$version-Windows-Setup.exe" | Select-Object Name, Length
} finally { Pop-Location }
