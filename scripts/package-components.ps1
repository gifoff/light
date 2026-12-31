param(
    [Parameter(Mandatory = $true)] [string]$Version,
    [Parameter(Mandatory = $true)] [string]$Light,
    [Parameter(Mandatory = $true)] [string]$OutDir,
    [Parameter(Mandatory = $true)] [string]$SigningKey,
    [Parameter(Mandatory = $true)] [string]$Pubkey,
    [string]$Commit = "",
    [string]$Date = ""
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8
$Version = $Version.Trim()
$Commit = $Commit.Trim()
$Date = $Date.Trim()
$Pubkey = $Pubkey.Trim()

if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$') {
    Write-Error "Invalid -Version '$Version': expected x.y.z or x.y.z-<prerelease>"
    exit 1
}
if (-not (Test-Path -LiteralPath $Light -PathType Leaf)) {
    Write-Error "Light binary not found: $Light"
    exit 1
}
if (-not (Test-Path -LiteralPath $SigningKey -PathType Leaf)) {
    Write-Error "SigningKey not found: $SigningKey"
    exit 1
}
$seedText = (Get-Content -LiteralPath $SigningKey -Raw).Trim()
if ($seedText -notmatch '^[0-9a-fA-F]{64}$') {
    Write-Error "Invalid -SigningKey: expected 64 hex chars (32-byte seed)"
    exit 1
}
if ($Pubkey.Trim() -notmatch '^[0-9a-fA-F]{64}$') {
    Write-Error "Invalid -Pubkey: expected 64 hex chars (32-byte public key)"
    exit 1
}
if ($Date -eq "") { $Date = [datetime]::UtcNow.ToString('yyyy-MM-dd') }
if (-not (Test-Path -LiteralPath $OutDir)) {
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
}
$repoRoot = Split-Path -Parent $PSScriptRoot

# Static component table: component name -> source crate dir (relative to repo root).
$componentTable = @(
    @{ Name = "light-fw-behavior-validation"; SourceDir = "crates/light-behavior-validation" },
    @{ Name = "light-fw-element-form";        SourceDir = "crates/light-element-form" },
    @{ Name = "light-fw-icons";              SourceDir = "crates/light-fw-icons" },
    @{ Name = "light-fw-ui";                SourceDir = "crates/light-fw-ui" }
)

# Parse [[components]] blocks from registry.toml.
$registryPath = Join-Path $repoRoot "crates/light-cli-core/registry.toml"
if (-not (Test-Path -LiteralPath $registryPath -PathType Leaf)) {
    Write-Error "Registry not found: $registryPath"
    exit 1
}
$registry = @{}
$current = $null
foreach ($line in Get-Content -LiteralPath $registryPath) {
    $t = $line.Trim()
    if ($t -eq "[[components]]") {
        $current = @{}
        continue
    }
    if ($t.StartsWith("[[") -or $t.StartsWith("[") -and $current -ne $null -and $t -ne "[[components]]") {
        $current = $null
        continue
    }
    if ($current -eq $null) { continue }
    if ($t.StartsWith('name = ')) {
        $current.Name = ($t.Split('=')[1].Trim().Trim('"'))
        $registry[$current.Name] = $current
    }
    elseif ($t.StartsWith('kind = ')) {
        $current.Kind = ($t.Split('=')[1].Trim().Trim('"'))
    }
    elseif ($t.StartsWith('version = ')) {
        $current.Version = ($t.Split('=')[1].Trim().Trim('"'))
    }
    elseif ($t.StartsWith('core = ')) {
        $current.Core = ($t.Split('=')[1].Trim().Trim('"'))
    }
    elseif ($t.StartsWith('light-features = ')) {
        $current.LightFeatures = @([regex]::Matches($t, '"([^"]*)"') | ForEach-Object { $_.Groups[1].Value })
    }
    elseif ($t.StartsWith('elements = ')) {
        $current.Elements = @([regex]::Matches($t, '"([^"]*)"') | ForEach-Object { $_.Groups[1].Value })
    }
    elseif ($t.StartsWith('attributes = ')) {
        $current.Attributes = @([regex]::Matches($t, '"([^"]*)"') | ForEach-Object { $_.Groups[1].Value })
    }
    elseif ($t.StartsWith('directives = ')) {
        $current.Directives = @([regex]::Matches($t, '"([^"]*)"') | ForEach-Object { $_.Groups[1].Value })
    }
}
# Entries are registered on their name line; the stored hashtable reference
# is mutated by subsequent field lines, so all fields are captured.
foreach ($entry in $componentTable) {
    if (-not $registry.ContainsKey($entry.Name)) {
        Write-Error "Component '$($entry.Name)' missing from registry.toml"
        exit 1
    }
}

Write-Warning "light-widget-datepicker skipped: registry placeholder only; examples/plugin-demo is package 'example-plugin-demo' (publish=false), not installable as light-widget-datepicker. No pack was faked."

$pubkeyFile = Join-Path ([System.IO.Path]::GetTempPath()) ("light-pubkey-" + [guid]::NewGuid().ToString('N') + ".hex")
try {
    [System.IO.File]::WriteAllText($pubkeyFile, ($Pubkey.Trim().ToLowerInvariant() + "`n"), [System.Text.UTF8Encoding]::new($false))

    $results = @()
    foreach ($entry in $componentTable) {
        $reg = $registry[$entry.Name]
        $sourceDir = Join-Path $repoRoot $entry.SourceDir
        if (-not (Test-Path -LiteralPath $sourceDir -PathType Container)) {
            Write-Error "Source dir missing for $($entry.Name): $sourceDir"
            exit 1
        }
        if ([string]::IsNullOrWhiteSpace($reg.Version) -or [string]::IsNullOrWhiteSpace($reg.Core)) {
            Write-Error "Registry entry for $($entry.Name) missing version/core"
            exit 1
        }
        $tags = @()
        foreach ($v in @($reg.Elements) + @($reg.Attributes) + @($reg.Directives)) {
            if ($v) { $tags += $v }
        }
        $tags = @($tags | Sort-Object -Unique)
        $features = @()
        if ($reg.ContainsKey('LightFeatures')) { $features = @($reg.LightFeatures | Sort-Object -Unique) }

        $packName = "$($entry.Name)-$($reg.Version).lightpack"
        $packPath = Join-Path $OutDir $packName
        $args = @("pack", "build", $entry.Name,
            "--source-dir", $sourceDir,
            "--version", $reg.Version,
            "--light-compat", $reg.Core,
            "--date", $Date,
            "--out", $packPath,
            "--signing-key", $SigningKey,
            "--json")
        if ($features.Count -gt 0) { $args += @("--features", ($features -join ",")) }
        if ($tags.Count -gt 0) { $args += @("--tags", ($tags -join ",")) }
        $buildOutput = & $Light @args
        if ($LASTEXITCODE -ne 0) {
            Write-Error "pack build failed for $($entry.Name): exit $LASTEXITCODE"
            exit 1
        }
        $sigPath = "$packPath.sig"
        if (-not (Test-Path -LiteralPath $packPath -PathType Leaf) -or -not (Test-Path -LiteralPath $sigPath -PathType Leaf)) {
            Write-Error "Pack or signature missing for $($entry.Name)"
            exit 1
        }
        $inspectOutput = & $Light pack inspect $packPath --pubkey $pubkeyFile --json
        if ($LASTEXITCODE -ne 0) {
            Write-Error "pack inspect failed for $($entry.Name): exit $LASTEXITCODE"
            exit 1
        }
        $inspectJson = $inspectOutput | ConvertFrom-Json
        $sigOk = $false; $chkOk = $false; $compatOk = $false
        if ($null -ne $inspectJson.signature_verified) { $sigOk = $inspectJson.signature_verified }
        elseif ($null -ne $inspectJson.verified) { $sigOk = $inspectJson.verified.signature }
        if ($null -ne $inspectJson.checksums_verified) { $chkOk = $inspectJson.checksums_verified }
        elseif ($null -ne $inspectJson.verified) { $chkOk = $inspectJson.verified.checksums }
        if ($null -ne $inspectJson.compatible) { $compatOk = $inspectJson.compatible }
        elseif ($null -ne $inspectJson.verified) { $compatOk = $inspectJson.verified.compatible }
        if (-not ($sigOk -and $chkOk -and $compatOk)) {
            Write-Error "pack inspect verification failed for $($entry.Name): signature=$sigOk checksums=$chkOk compatible=$compatOk"
            exit 1
        }
        $results += [pscustomobject]@{
            Name = $entry.Name
            Version = $reg.Version
            Kind = $reg.Kind
            LightCompat = $reg.Core
            Pack = $packName
            Signature = "$packName.sig"
            Sha256 = (Get-FileHash -LiteralPath $packPath -Algorithm SHA256).Hash.ToLowerInvariant()
            SigSha256 = (Get-FileHash -LiteralPath $sigPath -Algorithm SHA256).Hash.ToLowerInvariant()
            Size = (Get-Item -LiteralPath $packPath).Length
            Features = $features
            Tags = $tags
        }
        Write-Output "Pack: $packName (verified)"
    }

    $results = @($results | Sort-Object Name)
    function Format-JsonArray([string[]]$values) {
        if ($values.Count -eq 0) { return "[]" }
        return "[" + (($values | ForEach-Object { '"' + $_ + '"' }) -join ", ") + "]"
    }
    $lines = @()
    $lines += '{'
    $lines += '  "schema": 1,'
    $lines += '  "name": "light",'
    $lines += '  "version": "' + $Version + '",'
    $lines += '  "commit": "' + $Commit + '",'
    $lines += '  "components": ['
    for ($i = 0; $i -lt $results.Count; $i++) {
        $r = $results[$i]
        $comma = if ($i -lt $results.Count - 1) { ',' } else { '' }
        $lines += '    { "name": "' + $r.Name + '", "version": "' + $r.Version + '", "kind": "' + $r.Kind + '", "light_compat": "' + $r.LightCompat + '", "pack": "' + $r.Pack + '", "signature": "' + $r.Signature + '", "sha256": "' + $r.Sha256 + '", "sig_sha256": "' + $r.SigSha256 + '", "size": ' + $r.Size + ', "features": ' + (Format-JsonArray $r.Features) + ', "tags": ' + (Format-JsonArray $r.Tags) + ' }' + $comma
    }
    $lines += '  ]'
    $lines += '}'
    $indexText = ($lines -join "`n") + "`n"
    $indexPath = Join-Path $OutDir ("components-" + $Version + ".json")
    [System.IO.File]::WriteAllText($indexPath, $indexText, [System.Text.UTF8Encoding]::new($false))
    Write-Output "Components index: $indexPath"
}
finally {
    if (Test-Path -LiteralPath $pubkeyFile) { Remove-Item -LiteralPath $pubkeyFile -Force -ErrorAction SilentlyContinue }
}
