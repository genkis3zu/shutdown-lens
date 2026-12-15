<#
.SYNOPSIS
  リリース用の zip、SHA256SUMS.txt、winget のマニフェストを dist\ に作る（SPEC 4.8）。

.DESCRIPTION
  1. cargo build --release --locked（-NoBuild なら、ビルド済みの exe を使う）
  2. exe の版が Cargo.toml と同じか確かめる
  3. dist\shutdown-lens-<版>-x64.zip（exe、README、LICENSE、SECURITY）と dist\SHA256SUMS.txt
  4. dist\winget\manifests\g\genkis3zu\ShutdownLens\<版>\ に winget のマニフェスト（portable）

  winget のマニフェストに書くハッシュは、この zip のもの。GitHub のリリースに置く zip と
  同じものでなければならないので、リリースでは GitHub Actions（release.yml）が作ったものを使う。

.EXAMPLE
  ./scripts/package.ps1
  ./scripts/package.ps1 -NoBuild -Tag v0.4.0
#>
param(
    # ビルドせず、target\release\shutdown-lens.exe をそのまま使う
    [switch]$NoBuild,
    # 指定すると、v<版> と同じか確かめる（リリースのタグとの食い違いを防ぐ）
    [string]$Tag = '',
    # 配布場所（winget の InstallerUrl に使う）
    [string]$Repo = 'genkis3zu/shutdown-lens'
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

# BOM なしの UTF-8 で書く（Windows PowerShell 5.1 でも同じになるように）
function Write-Utf8([string]$Path, [string]$Text) {
    $dir = Split-Path $Path -Parent
    if ($dir) { New-Item -ItemType Directory -Force $dir | Out-Null }
    [IO.File]::WriteAllText((Join-Path $root $Path), $Text.Replace("`r`n", "`n"), (New-Object Text.UTF8Encoding $false))
}

$m = Select-String -Path Cargo.toml -Pattern '^version = "([0-9]+\.[0-9]+\.[0-9]+)"' | Select-Object -First 1
if (-not $m) { throw 'Cargo.toml の version を読めない' }
$version = $m.Matches[0].Groups[1].Value
if ($Tag -and $Tag -ne "v$version") { throw "タグ $Tag と Cargo.toml の版 $version が違う" }

if (-not $NoBuild) {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) {
        throw 'cargo build に失敗（常駐している exe が target\release にあると上書きできない。トレイから終了してから）'
    }
}
# CARGO_TARGET_DIR があれば cargo と同じくそこを使う
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$exe = Join-Path $targetDir 'release\shutdown-lens.exe'
if (-not (Test-Path $exe)) { throw "$exe がない" }
$exeVersion = (Get-Item $exe).VersionInfo.ProductVersion
if ($exeVersion -ne $version) { throw "exe の版 $exeVersion が Cargo.toml の $version と違う（ビルドし直す）" }

$dist = 'dist'
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
$name = "shutdown-lens-$version-x64"
$stage = Join-Path $dist $name
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe, README.md, LICENSE-MIT, LICENSE-APACHE, SECURITY.md $stage
$zip = Join-Path $dist "$name.zip"
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Remove-Item -Recurse -Force $stage

# sha256sum と同じ書式（ハッシュ、空白 2 つ、ファイル名）
$zipHash = (Get-FileHash $zip -Algorithm SHA256).Hash
$exeHash = (Get-FileHash $exe -Algorithm SHA256).Hash
Write-Utf8 (Join-Path $dist 'SHA256SUMS.txt') @"
$($zipHash.ToLower())  $name.zip
$($exeHash.ToLower())  shutdown-lens.exe

"@

# ---- winget のマニフェスト（portable。zip の中の exe を shutdown-lens コマンドとして登録） ----
$id = 'genkis3zu.ShutdownLens'
$manifestVersion = '1.10.0'
$schema = "https://aka.ms/winget-manifest"
$wdir = Join-Path $dist "winget\manifests\g\genkis3zu\ShutdownLens\$version"
$url = "https://github.com/$Repo/releases/download/v$version/$name.zip"
$today = Get-Date -Format 'yyyy-MM-dd'

Write-Utf8 (Join-Path $wdir "$id.yaml") @"
# yaml-language-server: `$schema=$schema.version.$manifestVersion.schema.json
PackageIdentifier: $id
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $manifestVersion

"@

Write-Utf8 (Join-Path $wdir "$id.installer.yaml") @"
# yaml-language-server: `$schema=$schema.installer.$manifestVersion.schema.json
PackageIdentifier: $id
PackageVersion: $version
MinimumOSVersion: 10.0.19045.0
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: shutdown-lens.exe
  PortableCommandAlias: shutdown-lens
UpgradeBehavior: uninstallPrevious
ReleaseDate: $today
Installers:
- Architecture: x64
  InstallerUrl: $url
  InstallerSha256: $zipHash
ManifestType: installer
ManifestVersion: $manifestVersion

"@

Write-Utf8 (Join-Path $wdir "$id.locale.en-US.yaml") @"
# yaml-language-server: `$schema=$schema.defaultLocale.$manifestVersion.schema.json
PackageIdentifier: $id
PackageVersion: $version
PackageLocale: en-US
Publisher: genkis3zu
PublisherUrl: https://github.com/genkis3zu
PublisherSupportUrl: https://github.com/$Repo/issues
PackageName: ShutdownLens
PackageUrl: https://github.com/$Repo
License: MIT OR Apache-2.0
LicenseUrl: https://github.com/$Repo/blob/main/LICENSE-MIT
ShortDescription: Names the processes that keep Windows from shutting down, before and after it happens.
Description: |-
  ShutdownLens stays in the tray. Before a shutdown or restart, it holds the shutdown and names windowless
  processes (dev servers, MCP servers, scripts) that would keep it from finishing, so you can cancel and
  go back. After a shutdown that stalled or was slow, it reports what held it up, from the Windows event log.
  No network access, no admin rights, no telemetry.
Moniker: shutdown-lens
Tags:
- shutdown
- restart
- diagnostics
- event-log
- tray
ReleaseNotesUrl: https://github.com/$Repo/releases/tag/v$version
ManifestType: defaultLocale
ManifestVersion: $manifestVersion

"@

Write-Utf8 (Join-Path $wdir "$id.locale.ja-JP.yaml") @"
# yaml-language-server: `$schema=$schema.locale.$manifestVersion.schema.json
PackageIdentifier: $id
PackageVersion: $version
PackageLocale: ja-JP
Publisher: genkis3zu
PackageName: ShutdownLens
License: MIT OR Apache-2.0
ShortDescription: Windows のシャットダウンが止まる原因のプロセスを、止まる前と後に名前で知らせます。
Description: |-
  トレイに常駐し、シャットダウン・再起動の直前に、残っていると止まりそうなウィンドウのないプロセス
  （開発サーバー、MCP サーバー、スクリプトなど）を名前で示して止め、キャンセルして作業に戻れるようにします。
  止まった・遅かったシャットダウンは、次の起動時にイベントログからレポートします。
  通信しません。管理者権限は要りません。
ManifestType: locale
ManifestVersion: $manifestVersion

"@

Write-Host "版 $version"
Write-Host "  $zip"
Write-Host "  SHA256 $zipHash"
Write-Host "  $wdir"
