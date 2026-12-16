# kq standalone installer (Windows).
#
#   powershell -ExecutionPolicy ByPass -c "irm https://raw.githubusercontent.com/kolto-labs/kotor-mcp/main/scripts/install.ps1 | iex"
#
# Optional env:
#   KQ_VERSION      release tag, e.g. v0.5.0 (default: latest)
#   KQ_INSTALL_DIR  install directory (default: $env:USERPROFILE\.local\bin)
#   KQ_REPO         GitHub repo (default: kolto-labs/kotor-mcp)

$ErrorActionPreference = "Stop"

$Repo = if ($env:KQ_REPO) { $env:KQ_REPO } else { "kolto-labs/kotor-mcp" }
$Version = if ($env:KQ_VERSION) { $env:KQ_VERSION } else { "latest" }
$BinDir = if ($env:KQ_INSTALL_DIR) { $env:KQ_INSTALL_DIR } else { Join-Path $env:USERPROFILE ".local\bin" }

function Get-AssetBase {
    if ($Version -eq "latest") {
        return "https://github.com/$Repo/releases/latest/download"
    }
    return "https://github.com/$Repo/releases/download/$Version"
}

function Get-Target {
    switch ($env:PROCESSOR_ARCHITECTURE) {
        "AMD64" { return "x86_64-pc-windows-msvc" }
        "ARM64" { return "aarch64-pc-windows-msvc" }
        default { return $null }
    }
}

function Test-Url([string]$Url) {
    try {
        $r = Invoke-WebRequest -Uri $Url -Method Head -UseBasicParsing
        return $r.StatusCode -lt 400
    } catch {
        return $false
    }
}

function Install-FromRelease {
    $target = Get-Target
    if (-not $target) { return $false }
    $base = Get-AssetBase
    $name = "kq-$target.exe"
    $url = "$base/$name"
    if (-not (Test-Url $url)) { return $false }

    New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
    $dest = Join-Path $BinDir "kq.exe"
    Write-Host "downloading $name ($Version)"
    Invoke-WebRequest -Uri $url -OutFile $dest -UseBasicParsing
    return $true
}

function Install-FromCargo {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        return $false
    }
    Write-Host "no prebuilt binary for this platform; building with cargo"
    $cargoRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("kq-cargo-" + [guid]::NewGuid())
    $cargoArgs = @("install", "--git", "https://github.com/$Repo", "--locked", "--root", $cargoRoot)
    if ($Version -ne "latest") {
        $cargoArgs += @("--tag", $Version)
    }
    try {
        & cargo @cargoArgs kq-cli | Out-Host
        if ($LASTEXITCODE -ne 0) {
            throw "Cargo failed to install kq (exit $LASTEXITCODE)."
        }
        New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
        Copy-Item -LiteralPath (Join-Path $cargoRoot "bin\kq.exe") -Destination (Join-Path $BinDir "kq.exe") -Force
        return $true
    } finally {
        if (Test-Path -LiteralPath $cargoRoot) {
            Remove-Item -LiteralPath $cargoRoot -Recurse -Force
        }
    }
}

if ((Install-FromRelease) -or (Install-FromCargo)) {
    $kq = Join-Path $BinDir "kq.exe"
    Write-Host "installed $(& $kq --version) -> $kq"
} else {
    Write-Error @"
kq-install: no prebuilt Windows binary yet, and cargo is not on PATH.
Install Rust from https://rustup.rs/ then re-run this script:

  irm https://win.rustup.rs -OutFile rustup-init.exe
  .\rustup-init.exe -y
"@
}
