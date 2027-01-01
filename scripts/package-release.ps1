param(
    [Parameter(Mandatory = $true)] [string]$Version,
    [Parameter(Mandatory = $true)] [string]$Target,
    [Parameter(Mandatory = $true)] [string]$Binary,
    [Parameter(Mandatory = $true)] [string]$OutDir
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$') {
    Write-Error "Invalid -Version '$Version': expected x.y.z or x.y.z-<prerelease>"
    exit 1
}
if ([string]::IsNullOrWhiteSpace($Target)) {
    Write-Error "Invalid -Target: must not be empty"
    exit 1
}
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    Write-Error "Binary not found: $Binary"
    exit 1
}
if (-not (Test-Path -LiteralPath $OutDir)) {
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
}

$targetIsWindows = $Target.Contains('-windows-')
$binaryName = if ($targetIsWindows) { 'light.exe' } else { 'light' }
$ext = if ($targetIsWindows) { 'zip' } else { 'tar.gz' }
$archiveName = "light-$Version-$Target.$ext"
$archivePath = Join-Path $OutDir $archiveName

$staging = Join-Path ([System.IO.Path]::GetTempPath()) ("light-package-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $staging | Out-Null
try {
    Copy-Item -LiteralPath $Binary -Destination (Join-Path $staging $binaryName) -Force

    if ($targetIsWindows) {
        Add-Type -AssemblyName System.IO.Compression -ErrorAction Stop
        $dest = [System.IO.Path]::GetFullPath($archivePath)
        $stream = [System.IO.File]::Create($dest)
        try {
            $zip = New-Object System.IO.Compression.ZipArchive($stream, [System.IO.Compression.ZipArchiveMode]::Create, $false)
            try {
                $entry = $zip.CreateEntry($binaryName, [System.IO.Compression.CompressionLevel]::Optimal)
                $entry.LastWriteTime = [datetime]::SpecifyKind([datetime]::new(1980, 1, 1, 0, 0, 0), [System.DateTimeKind]::Utc)
                $entryStream = $entry.Open()
                try {
                    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $staging $binaryName))
                    $entryStream.Write($bytes, 0, $bytes.Length)
                } finally { $entryStream.Dispose() }
            } finally { $zip.Dispose() }
        } finally { $stream.Dispose() }
    } else {
        if (-not (Get-Command tar -ErrorAction SilentlyContinue)) {
            Write-Error "tar not found: required to create .tar.gz archives"
            exit 1
        }
        # Deterministic where practical: GNU tar supports --mtime/--sort/--owner;
        # Windows bsdtar does not, so fall back to a fixed file mtime.
        $tarVersion = & tar --version 2>$null | Select-Object -First 1
        if ($tarVersion -like 'GNU tar*') {
            tar -czf $archivePath --mtime='1980-01-01 00:00:00' --sort=name --owner=0 --group=0 --numeric-owner -C $staging $binaryName
        } else {
            (Get-Item -LiteralPath (Join-Path $staging $binaryName)).LastWriteTime = [datetime]::new(1980, 1, 1, 0, 0, 0)
            tar -czf $archivePath -C $staging $binaryName
        }
        if ($LASTEXITCODE -ne 0) {
            Write-Error "tar failed with exit code $LASTEXITCODE"
            exit 1
        }
    }
} finally {
    if (Test-Path -LiteralPath $staging) {
        Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if (-not (Test-Path -LiteralPath $archivePath -PathType Leaf)) {
    Write-Error "Archive was not created: $archivePath"
    exit 1
}
$hash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
$size = (Get-Item -LiteralPath $archivePath).Length
Write-Output "Archive: $archivePath"
Write-Output "SHA256: $hash"
Write-Output "Size: $size"
