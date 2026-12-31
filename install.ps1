# light installer (Windows PowerShell 5.1 / pwsh 7).
# Signature verification contract (fail-closed, no unsigned fallback):
#   ssh-keygen -Y verify -f <allowed_signers> -I light-release -n light-release -s SHA256SUMS.sig < SHA256SUMS
# Overrides: -RepoUrl/$env:LIGHT_REPO_URL, -Version/$env:LIGHT_VERSION,
#            -InstallDir/$env:LIGHT_INSTALL_DIR, -Target/$env:LIGHT_TARGET,
#            -AllowedSigners/$env:LIGHT_ALLOWED_SIGNERS.
param(
    [string]$RepoUrl = "",
    [string]$Version = "",
    [string]$InstallDir = "",
    [string]$Target = "",
    [string]$AllowedSigners = ""
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

function Fail([string]$What, [string]$Why, [string]$Action) {
    Write-Error "Install failed: $What. $Why. Action: $Action"
    exit 1
}

if ($RepoUrl -eq "") { $RepoUrl = $env:LIGHT_REPO_URL }
if ($RepoUrl -eq "") { $RepoUrl = "https://github.com/gifoff/light" }
$RepoUrl = $RepoUrl.TrimEnd('/')
if ($Version -eq "") { $Version = $env:LIGHT_VERSION }
if ($Version -eq "") { $Version = "latest" }
if ($Target -eq "") { $Target = $env:LIGHT_TARGET }
if ($InstallDir -eq "") { $InstallDir = $env:LIGHT_INSTALL_DIR }
if ($InstallDir -eq "") {
    if ($env:LOCALAPPDATA) { $InstallDir = Join-Path $env:LOCALAPPDATA 'light\bin' }
    elseif ($env:HOME) { $InstallDir = Join-Path $env:HOME '.local\bin' }
    else { Fail "No install directory" "LOCALAPPDATA and HOME are not set" "Set -InstallDir or LIGHT_INSTALL_DIR" }
}
if ($AllowedSigners -eq "") { $AllowedSigners = $env:LIGHT_ALLOWED_SIGNERS }

$SupportedTargets = @(
    'x86_64-unknown-linux-gnu', 'aarch64-unknown-linux-gnu',
    'x86_64-unknown-linux-musl', 'aarch64-unknown-linux-musl',
    'x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc',
    'x86_64-apple-darwin', 'aarch64-apple-darwin'
)
if ($Target -eq "") {
    switch ($env:PROCESSOR_ARCHITECTURE) {
        'AMD64' { $Target = 'x86_64-pc-windows-msvc' }
        'ARM64' { $Target = 'aarch64-pc-windows-msvc' }
        default {
            Fail "Unknown platform architecture '$($env:PROCESSOR_ARCHITECTURE)'" "Target detection failed" "Set -Target or LIGHT_TARGET to one of: $($SupportedTargets -join ', ')"
        }
    }
}
if ($SupportedTargets -notcontains $Target) {
    Fail "Unknown target '$Target'" "Not a supported target" "Use one of: $($SupportedTargets -join ', ')"
}
if ($Version -ne 'latest' -and $Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$') {
    Fail "Invalid version '$Version'" "Expected x.y.z, x.y.z-<prerelease> or latest" "Pass -Version x.y.z, x.y.z-<prerelease> or latest"
}

if (-not (Get-Command ssh-keygen -ErrorAction SilentlyContinue)) {
    # Windows OpenSSH default install location may not be on PATH.
    $fallbackKeygen = if ($env:SystemRoot) { Join-Path $env:SystemRoot 'System32\OpenSSH\ssh-keygen.exe' } else { $null }
    if ($fallbackKeygen -and (Test-Path -LiteralPath $fallbackKeygen -PathType Leaf)) {
        $env:PATH = (Split-Path -Parent $fallbackKeygen) + ';' + $env:PATH
    } else {
        Fail "ssh-keygen not found" "Signature verification requires ssh-keygen" "Install OpenSSH and retry (no unsigned fallback)"
    }
}

$base = if ($Version -eq 'latest') { "$RepoUrl/releases/latest/download" } else { "$RepoUrl/releases/download/v$Version" }
$tmpRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("light-install-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmpRoot | Out-Null
try {
    $allowedPath = $AllowedSigners
    if ($allowedPath -eq "") {
        $allowedPath = Join-Path $tmpRoot 'allowed_signers'
        # Embedded release public key (allowed-signers line).
        [System.IO.File]::WriteAllText($allowedPath, "light-release ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMaMwYB1CNbv6++vTMrsKz3hM88XSWq08S/KJJCiUr/b`n", [System.Text.UTF8Encoding]::new($false))
    }
    if (-not (Test-Path -LiteralPath $allowedPath -PathType Leaf)) {
        Fail "Allowed signers file not found: $allowedPath" "Signature verification requires it" "Check -AllowedSigners or LIGHT_ALLOWED_SIGNERS"
    }
    foreach ($name in @('light-release.json', 'SHA256SUMS', 'SHA256SUMS.sig')) {
        try {
            Invoke-WebRequest -Uri "$base/$name" -OutFile (Join-Path $tmpRoot $name) -ErrorAction Stop
        } catch {
            Fail "Download failed: $base/$name" "HTTP error: $($_.Exception.Message)" "Check RepoUrl, version and network, then retry"
        }
    }
    $sumsPath = Join-Path $tmpRoot 'SHA256SUMS'
    $sigPath = Join-Path $tmpRoot 'SHA256SUMS.sig'
    $manifestPath = Join-Path $tmpRoot 'light-release.json'
    # Feed SHA256SUMS on stdin via a process (PowerShell 5.1 has no < redirection).
    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = New-Object System.Diagnostics.ProcessStartInfo
    $proc.StartInfo.FileName = 'ssh-keygen'
    $proc.StartInfo.Arguments = "-Y verify -f `"$allowedPath`" -I light-release -n light-release -s `"$sigPath`""
    $proc.StartInfo.RedirectStandardInput = $true
    $proc.StartInfo.RedirectStandardError = $true
    $proc.StartInfo.UseShellExecute = $false
    $proc.Start()
    $bytes = [System.IO.File]::ReadAllBytes($sumsPath)
    try {
        $proc.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
        $proc.StandardInput.BaseStream.Flush()
    } catch {
        # ssh-keygen may exit early (e.g. invalid signature) and close the pipe
        # before stdin is fully written; the exit code and stderr below decide.
    } finally {
        try { $proc.StandardInput.Close() } catch { }
    }
    $stderr = $proc.StandardError.ReadToEnd()
    $proc.WaitForExit()
    if ($proc.ExitCode -ne 0) {
        Fail "Signature verification failed" "ssh-keygen verify exit $($proc.ExitCode): $stderr" "Do not trust this release; check the signature/allowed signers"
    }
    $sumsText = [System.IO.File]::ReadAllText($sumsPath)
    $sums = @{}
    foreach ($line in ($sumsText -split "`n")) {
        if ($line.Trim() -eq "") { continue }
        $parts = $line -split '\s+'
        if ($parts.Count -lt 2) { Fail "Malformed SHA256SUMS" "Line: $line" "Re-download the release" }
        $sums[$parts[1]] = $parts[0].ToLowerInvariant()
    }
    $manifestHash = (Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if (-not $sums.ContainsKey('light-release.json') -or $sums['light-release.json'] -ne $manifestHash) {
        Fail "Manifest checksum mismatch" "light-release.json hash does not match SHA256SUMS" "Re-download the release"
    }
    $manifest = Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json
    if ($Version -ne 'latest' -and $manifest.version -ne $Version) {
        Fail "Manifest version mismatch" "Manifest version '$($manifest.version)' != requested '$Version'" "Request the manifest version or fix the release"
    }
    $entry = $manifest.targets | Where-Object { $_.target -eq $Target } | Select-Object -First 1
    if (-not $entry) {
        Fail "Target '$Target' not in manifest" "Supported targets: $(($manifest.targets | ForEach-Object { $_.target }) -join ', ')" "Set -Target to a listed target"
    }
    if (-not $sums.ContainsKey($entry.archive) -or $sums[$entry.archive] -ne $entry.sha256.ToLowerInvariant()) {
        Fail "Archive checksum entry mismatch" "Manifest sha256 for $($entry.archive) does not match SHA256SUMS" "Re-download the release"
    }
    $archivePath = Join-Path $tmpRoot $entry.archive
    try {
        Invoke-WebRequest -Uri "$base/$($entry.archive)" -OutFile $archivePath -ErrorAction Stop
    } catch {
        Fail "Archive download failed: $base/$($entry.archive)" "HTTP error: $($_.Exception.Message)" "Check RepoUrl and network, then retry"
    }
    $actualHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne $entry.sha256.ToLowerInvariant()) {
        Fail "Archive checksum mismatch" "Expected $($entry.sha256), got $actualHash" "Re-download the archive"
    }
    if ((Get-Item -LiteralPath $archivePath).Length -ne $entry.size) {
        Fail "Archive size mismatch" "Expected $($entry.size) bytes" "Re-download the archive"
    }
    $extractDir = Join-Path $tmpRoot 'extract'
    New-Item -ItemType Directory -Force -Path $extractDir | Out-Null
    if ($entry.format -eq 'zip') {
        Expand-Archive -LiteralPath $archivePath -DestinationPath $extractDir -Force
    } elseif ($entry.format -eq 'tar.gz') {
        & tar -xzf $archivePath -C $extractDir
        if ($LASTEXITCODE -ne 0) { Fail "Archive extraction failed" "tar exit $LASTEXITCODE" "Re-download the archive" }
    } else {
        Fail "Unknown archive format '$($entry.format)'" "Only zip and tar.gz are supported" "Re-download the release"
    }
    $binaryName = if ($Target.Contains('-windows-')) { 'light.exe' } else { 'light' }
    $srcBinary = Join-Path $extractDir $binaryName
    if (-not (Test-Path -LiteralPath $srcBinary -PathType Leaf)) {
        Fail "Binary '$binaryName' not in archive" "Archive layout is unexpected" "Re-download the archive"
    }
    $srcHash = (Get-FileHash -LiteralPath $srcBinary -Algorithm SHA256).Hash.ToLowerInvariant()
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $destBinary = Join-Path $InstallDir $binaryName
    if (Test-Path -LiteralPath $destBinary -PathType Leaf) {
        $existingHash = (Get-FileHash -LiteralPath $destBinary -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($existingHash -eq $srcHash) {
            Write-Output "Already up-to-date: $destBinary ($($manifest.version))"
            return
        }
    }
    $tmpDest = Join-Path $InstallDir ".light.tmp-$([guid]::NewGuid().ToString('N'))"
    Copy-Item -LiteralPath $srcBinary -Destination $tmpDest -Force
    Move-Item -LiteralPath $tmpDest -Destination $destBinary -Force
    Write-Output "Installed light $($manifest.version) to $destBinary"
} finally {
    if (Test-Path -LiteralPath $tmpRoot) {
        Remove-Item -LiteralPath $tmpRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
