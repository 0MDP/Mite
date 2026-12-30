# Makes what is offered for download from a release build, in target\dist:
# the file that installs Mite, a portable copy, the icons, and checksums.
#
#   cargo build --release --target x86_64-pc-windows-msvc
#   .\tools\package.ps1 -Target x86_64-pc-windows-msvc
#
# With -NoIcons the packages leave out the icons, which are not open source: Mite
# downloads them from the release once somebody accepts their terms.
param([string]$Target = '', [switch]$NoIcons)
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$arch = if ($Target -like 'aarch64*') { 'arm64' } else { 'x64' }
$built = if ($Target) { "$root\target\$Target\release" } else { "$root\target\release" }
$dist = "$root\target\dist"
$name = "$dist\Mite-$version-$arch"
New-Item -ItemType Directory -Force $dist | Out-Null

# The tool runs here, whatever the program is built for.
cargo run --quiet --manifest-path "$root\Cargo.toml" --example pack -- "$built\mite.exe" $(if ($NoIcons) { '-' } else { "$built\mite.icons" }) "$name-setup.exe"
if ($LASTEXITCODE) { throw 'The setup file could not be packed.' }

$folder = "$dist\Mite-portable-$arch"
if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
New-Item -ItemType Directory "$folder\data" | Out-Null
Copy-Item "$built\mite.exe", "$root\LICENSE" $folder
if (-not $NoIcons) { Copy-Item "$built\mite.icons" $folder }
Set-Content "$folder\data\about.txt" @'
As long as this folder is here, Mite keeps its settings and everything else in it
instead of in your user folder. Delete it to have Mite work as usual.
'@
Compress-Archive -Force "$folder\*" "$folder.zip"
Remove-Item -Recurse -Force $folder

# Tells which lines of the code the addresses in a report of a crash belong to.
if (Test-Path "$built\mite.pdb") {
    Compress-Archive -Force "$built\mite.pdb" "$dist\Mite-symbols-$arch.zip"
}

# Mite gets them again from here if somebody agrees to their terms later.
Copy-Item "$built\mite.icons" $dist
$sums = Get-ChildItem $dist -File | Where-Object Name -notlike 'SHA256*' | Sort-Object Name | ForEach-Object {
    "{0}  {1}`n" -f (Get-FileHash $_.FullName).Hash.ToLower(), $_.Name
}
-join $sums | Set-Content -NoNewline "$dist\SHA256SUMS.txt"
Get-ChildItem $dist -File | ForEach-Object { '{0,-36} {1,6:N1} MB' -f $_.Name, ($_.Length / 1MB) }
