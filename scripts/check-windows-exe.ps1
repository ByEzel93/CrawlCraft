# Fails when a built crawlcraft.exe lacks its icon, name or version.
#
# Usage: scripts/check-windows-exe.ps1 target/release/crawlcraft.exe
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = "Stop"

$want = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$info = (Get-Item $Exe).VersionInfo
if ($info.ProductName -ne "CrawlCraft") { throw "The product name is '$($info.ProductName)'" }
if (-not "$($info.ProductVersion)".StartsWith($want)) { throw "The version is '$($info.ProductVersion)', not $want" }

# The icon's 48 px picture, which the program uses nowhere else, is stored in it as it is in the file.
$latin = [System.Text.Encoding]::GetEncoding(28591)
$picture = $latin.GetString([System.IO.File]::ReadAllBytes((Resolve-Path "assets/app-icon/hicolor/48x48/apps/crawlcraft.png")))
$program = $latin.GetString([System.IO.File]::ReadAllBytes((Resolve-Path $Exe)))
if ($program.IndexOf($picture, [System.StringComparison]::Ordinal) -lt 0) { throw "The icon is missing" }
Write-Output "$Exe`: CrawlCraft $($info.ProductVersion), with its icon"
