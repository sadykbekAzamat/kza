# Installs kzrunb, the KZA command-line tool, on Windows 10 or 11 from a GitHub release:
#
#   irm https://raw.githubusercontent.com/sadykbekAzamat/kza/main/install.ps1 | iex
#
# Environment variables (as in install.sh):
#   KZA_VERSION           a release such as v0.3.0 (default: the latest)
#   KZA_INSTALL_DIR       where kzrunb goes (default: %USERPROFILE%\.kza\bin)
#   KZA_NO_MODIFY_PATH=1  do not add that directory to the user's PATH
#   KZA_DOWNLOAD_URL      where the archives are, instead of GitHub (for testing)
#
# This file is ASCII on purpose: Windows PowerShell 5.1 reads a saved script without a
# byte-order mark in the ANSI code page, which would garble Kazakh letters.

$ErrorActionPreference = 'Stop'
# Invoke-WebRequest is many times slower while it draws a progress bar.
$ProgressPreference = 'SilentlyContinue'
# Windows PowerShell 5.1 may not offer TLS 1.2, which GitHub requires, by default.
[Net.ServicePointManager]::SecurityProtocol =
    [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$repo = 'sadykbekAzamat/kza'

$arch = 'x64'
try {
    if ("$([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture)" -eq 'Arm64') {
        $arch = 'arm64'
    }
} catch {
    if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64') {
        $arch = 'arm64'
    }
}

$name = "kzrunb-windows-$arch"
if ($env:KZA_DOWNLOAD_URL) {
    $base = $env:KZA_DOWNLOAD_URL
} elseif ($env:KZA_VERSION) {
    $base = "https://github.com/$repo/releases/download/$($env:KZA_VERSION)"
} else {
    $base = "https://github.com/$repo/releases/latest/download"
}
if ($env:KZA_INSTALL_DIR) {
    $dir = $env:KZA_INSTALL_DIR
} else {
    $dir = Join-Path $HOME '.kza\bin'
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("kza-install-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Write-Host "... downloading $name ($base)"
    $zip = Join-Path $tmp "$name.zip"
    $sums = Join-Path $tmp 'SHA256SUMS'
    Invoke-WebRequest -UseBasicParsing -Uri "$base/$name.zip" -OutFile $zip
    Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile $sums

    $pattern = '^([0-9a-fA-F]{64}) [ *]?' + [regex]::Escape("$name.zip") + '$'
    $line = Get-Content $sums | Where-Object { $_ -match $pattern } | Select-Object -First 1
    if (-not $line) { throw "SHA256SUMS does not list $name.zip" }
    $expected = ($line -split ' ')[0]
    $actual = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash
    if ($actual -ne $expected) { throw "$name.zip is damaged (wrong SHA-256): try again" }

    Expand-Archive -Path $zip -DestinationPath $tmp -Force
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item -Path (Join-Path $tmp "$name\kzrunb.exe") -Destination (Join-Path $dir 'kzrunb.exe') -Force
} finally {
    Remove-Item -Recurse -Force -Path $tmp -ErrorAction SilentlyContinue
}

$exe = Join-Path $dir 'kzrunb.exe'
Write-Host "Installed $(& $exe --version): $exe"

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$parts = @($userPath -split ';' | Where-Object { $_ })
if ($parts -notcontains $dir) {
    if ($env:KZA_NO_MODIFY_PATH -eq '1') {
        Write-Host "Add $dir to PATH to run kzrunb from anywhere."
    } else {
        [Environment]::SetEnvironmentVariable('Path', (($parts + $dir) -join ';'), 'User')
        $env:Path = "$dir;$env:Path"
        Write-Host "Added $dir to your PATH. Open a new terminal to use kzrunb."
    }
}

Write-Host ''
Write-Host 'Start:      kzrunb new salem; cd salem; kzrunb run'
Write-Host 'Build .exe: kzrunb setup   (once), then: kzrunb build main.kza'
