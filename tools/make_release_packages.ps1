# Build the Windows release package (MSI) for the VIDI wallet.
#
# Produces build/release/vidi-wallet-<version>-x64.msi from a release build
# of crates/vidi-wallet (no GPU/CUDA faces). Requires on PATH: cargo,
# rustc, wix 5 (dotnet tool) plus the WixToolset.UI.wixext extension; and a
# checkout of the full monorepo, since the wallet depends on sibling repos
# via relative paths.
#
# Files are staged under build/pkg-win and the MSI lands under
# build/release/. The build/ tree is git-ignored.
param(
    # Dedicated build dir: NEVER point this at a target dir whose binary a
    # live process may be executing - Windows locks running executables and
    # silently overwriting an in-use binary in place is a hazard.
    [string]$CargoTargetDir = "target-relpkg"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot   # tools/ -> repo root

Push-Location $root
try {
    # 1. version straight from the crate manifest
    $meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    $version = ($meta.packages | Where-Object { $_.name -eq "vidi-wallet" }).version
    if (-not $version) { throw "vidi-wallet package not found in cargo metadata" }

    # 2. plain release build (offline keygen/show; no GPU anywhere)
    $env:CARGO_TARGET_DIR = Join-Path $root $CargoTargetDir
    cargo build --release -p vidi-wallet
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit $LASTEXITCODE" }
    $exe = Join-Path $env:CARGO_TARGET_DIR "release\vidi-wallet.exe"

    # 3. staging tree
    $staging = Join-Path $root "build\pkg-win"
    New-Item -ItemType Directory -Force $staging | Out-Null
    Copy-Item $exe (Join-Path $staging "vidi-wallet.exe") -Force
    foreach ($f in @("README.md", "LICENSE", "NOTICE")) {
        Copy-Item (Join-Path $root $f) (Join-Path $staging $f) -Force
    }

    # 4. build provenance record shipped inside the package
    $gitSha = git rev-parse HEAD
    $rustcV = rustc --version
    $built = Get-Date -Format "yyyy-MM-ddTHH:mm:sszzz"
    @"
VIDI wallet release package (Windows)
version: $version
git commit: $gitSha
built: $built
host: windows/amd64, msi
rustc: $rustcV
faces: keygen and show are fully offline; balance/send/lock/unlock/governance need a node >= v0.3 (vidi-node, not bundled)
"@ | Set-Content -Encoding utf8NoBOM (Join-Path $staging "BUILD-INFO.txt")

    # 5. compile the installer database
    $release = Join-Path $root "build\release"
    New-Item -ItemType Directory -Force $release | Out-Null
    $msi = Join-Path $release ("vidi-wallet-$version-x64.msi")
    wix build -arch x64 `
        -d "Version=$version" `
        -d "StagingDir=$staging" `
        -ext WixToolset.UI.wixext `
        -o $msi (Join-Path $root "packaging\msi\Package.wxs")
    if ($LASTEXITCODE -ne 0) { throw "wix build failed with exit $LASTEXITCODE" }
    Write-Host "OK $msi"
} finally {
    Pop-Location
}
