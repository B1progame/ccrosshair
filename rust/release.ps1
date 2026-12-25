# Tests, builds and names the setup file the way 1.x clients expect. Publishes nothing.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location $PSScriptRoot
# Keep the builder's user name and folders out of the shipped programs.
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~ --remap-path-prefix=$(Split-Path $PSScriptRoot)=."

Push-Location ui; trunk build --release; Pop-Location
cargo test
cargo build --release
Push-Location installer; cargo test --release; cargo build --release; Pop-Location

$version = (Select-String -Path app\Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
New-Item -ItemType Directory -Force dist | Out-Null
$setup = "dist\CrosshairOverlay-Setup-$version.exe"
Copy-Item installer\target\release\CrosshairOverlay-Setup.exe $setup -Force
Get-FileHash $setup -Algorithm SHA256 | Format-List Hash, Path
