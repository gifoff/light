param(
    [Parameter(Mandatory = $true)] [string]$DistDir,
    [Parameter(Mandatory = $true)] [string]$Version,
    [Parameter(Mandatory = $true)] [string]$Commit,
    [string]$SigningKey = "",
    [string]$OutDir = ""
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8
$Version = $Version.Trim()
$Commit = $Commit.Trim()

if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$') {
    Write-Error "Invalid -Version '$Version': expected x.y.z or x.y.z-<prerelease>"
    exit 1
}
if ([string]::IsNullOrWhiteSpace($Commit)) {
    Write-Error "Invalid -Commit: must not be empty"
    exit 1
}
if (-not (Test-Path -LiteralPath $DistDir -PathType Container)) {
    Write-Error "DistDir not found: $DistDir"
    exit 1
}
if ($OutDir -eq "") { $OutDir = $DistDir }
if (-not (Test-Path -LiteralPath $OutDir)) {
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
}
if ($SigningKey -ne "" -and -not (Test-Path -LiteralPath $SigningKey -PathType Leaf)) {
    Write-Error "SigningKey not found: $SigningKey"
    exit 1
}
if ($SigningKey -ne "") { $SigningKey = (Resolve-Path -LiteralPath $SigningKey).Path }

$pattern = '^light-' + [regex]::Escape($Version) + '-([a-z0-9][a-z0-9_-]*)\.(zip|tar\.gz)$'
$entries = @()
foreach ($file in Get-ChildItem -LiteralPath $DistDir -File) {
    if ($file.Name -match $pattern) {
        $entries += [pscustomobject]@{
            Target   = $Matches[1]
            Archive  = $file.Name
            Format   = $Matches[2]
            Sha256   = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            Size     = $file.Length
        }
    }
}
if ($entries.Count -eq 0) {
    Write-Error "No archives matching light-$Version-<target>.(zip|tar.gz) in $DistDir"
    exit 1
}
$entries = @($entries | Sort-Object Target)

$lines = @()
$lines += '{'
$lines += '  "schema": 1,'
$lines += '  "name": "light",'
$lines += '  "version": "' + $Version + '",'
$lines += '  "tag": "v' + $Version + '",'
$lines += '  "commit": "' + $Commit + '",'
$lines += '  "targets": ['
for ($i = 0; $i -lt $entries.Count; $i++) {
    $e = $entries[$i]
    $comma = if ($i -lt $entries.Count - 1) { ',' } else { '' }
    $lines += '    { "target": "' + $e.Target + '", "archive": "' + $e.Archive + '", "format": "' + $e.Format + '", "sha256": "' + $e.Sha256 + '", "size": ' + $e.Size + ' }' + $comma
}
$lines += '  ]'
$lines += '}'
$manifestText = ($lines -join "`n") + "`n"
$manifestPath = Join-Path $OutDir 'light-release.json'
[System.IO.File]::WriteAllText($manifestPath, $manifestText, [System.Text.UTF8Encoding]::new($false))

$manifestHash = (Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash.ToLowerInvariant()
$sumLines = @()
foreach ($e in $entries) {
    $sumLines += "$($e.Sha256)  $($e.Archive)"
}
$sumLines += "$manifestHash  light-release.json"
# Additive (S3.6): include component packs, signatures and the index when present.
$extraNames = @()
foreach ($file in Get-ChildItem -LiteralPath $DistDir -File) {
    if ($file.Name -like '*.lightpack' -or $file.Name -like '*.lightpack.sig' -or $file.Name -eq ('components-' + $Version + '.json')) {
        $extraNames += $file.Name
    }
}
foreach ($name in @($extraNames | Sort-Object)) {
    $hash = (Get-FileHash -LiteralPath (Join-Path $DistDir $name) -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumLines += "$hash  $name"
}
$sumLines = @($sumLines | Sort-Object { ($_ -split '\s+')[1] })
$sumsText = ($sumLines -join "`n") + "`n"
$sumsPath = Join-Path $OutDir 'SHA256SUMS'
[System.IO.File]::WriteAllText($sumsPath, $sumsText, [System.Text.UTF8Encoding]::new($false))

if ($SigningKey -ne "") {
    if (-not (Get-Command ssh-keygen -ErrorAction SilentlyContinue)) {
        Write-Error "ssh-keygen not found: required to sign SHA256SUMS"
        exit 1
    }
    $sigPath = Join-Path $OutDir 'SHA256SUMS.sig'
    if (Test-Path -LiteralPath $sigPath) { Remove-Item -LiteralPath $sigPath -Force }
    $pubPath = $SigningKey + '.pub'
    $derivedPub = $false
    if (-not (Test-Path -LiteralPath $pubPath -PathType Leaf)) {
        $derivedPubText = & ssh-keygen -y -f $SigningKey 2>$null
        if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($derivedPubText)) {
            Write-Error "Failed to derive public key from signing key"
            exit 1
        }
        [System.IO.File]::WriteAllText($pubPath, ($derivedPubText.Trim() + "`n"), [System.Text.UTF8Encoding]::new($false))
        $derivedPub = $true
    }
    Push-Location $OutDir
    try {
        # Signature contract: ssh-keygen -Y sign -f <key> -n light-release SHA256SUMS -> SHA256SUMS.sig
        & ssh-keygen -Y sign -f $SigningKey -n light-release SHA256SUMS
        if ($LASTEXITCODE -ne 0) {
            Write-Error "ssh-keygen signing failed with exit code $LASTEXITCODE"
            exit 1
        }
    } finally {
        Pop-Location
        if ($derivedPub -and (Test-Path -LiteralPath $pubPath -PathType Leaf)) {
            Remove-Item -LiteralPath $pubPath -Force
        }
    }
    if (-not (Test-Path -LiteralPath (Join-Path $OutDir 'SHA256SUMS.sig') -PathType Leaf)) {
        Write-Error "SHA256SUMS.sig was not created"
        exit 1
    }
}
Write-Output "Manifest: $manifestPath"
Write-Output "SHA256SUMS: $sumsPath"
if (Test-Path -LiteralPath (Join-Path $OutDir 'SHA256SUMS.sig') -PathType Leaf) {
    Write-Output "Signature: $(Join-Path $OutDir 'SHA256SUMS.sig')"
}
