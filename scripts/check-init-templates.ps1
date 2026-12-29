# Проверка всех шаблонов `light init`: генерация проектов и `cargo check`.
# Запуск из корня репозитория (pwsh, Windows/Linux/macOS):
#     pwsh scripts/check-init-templates.ps1
# Предварительно собранный бинарник `light` ищется в target/release,
# затем target/debug; иначе скрипт собирает его (`cargo build -p light --release`).
# Зависимости порождённых проектов переписываются на path-зависимости
# workspace (crates/...), чтобы проверка не требовала публикации на crates.io.
# Все `cargo check` делят один CARGO_TARGET_DIR; при неудаче `--offline`
# повторяется без `--offline` (лог помечает это как fallback).
# Не-`--offline` fallback не скрывает реальный провал: `cargo check` без флага
# всё равно должен пройти. При любом провале скрипт выходит non-zero и
# печатает итоговый список шаблонов.

param(
    [string]$LightBin = $env:LIGHT_BIN,
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [string]$WorkDir = "",
    [string]$LogFile = ""
)
$ErrorActionPreference = "Continue"
$env:CARGO_BUILD_JOBS = $env:CARGO_BUILD_JOBS
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = "2" }

if (-not $WorkDir) {
    $stamp = Get-Date -Format "yyyyMMdd_HHmmss"
    $WorkDir = Join-Path $RepoRoot "target/temp/init-templates-$stamp"
}
if (-not $LogFile) { $LogFile = Join-Path $WorkDir "results.log" }
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $WorkDir "target-shared") | Out-Null
$env:CARGO_TARGET_DIR = Join-Path $WorkDir "target-shared"

function Log {
    param([string]$Message)
    $line = "$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss') $Message"
    Write-Host $line
    Add-Content -LiteralPath $LogFile -Value $line -Encoding utf8
}

$exeExt = if ($IsWindows) { ".exe" } else { "" }
if (-not $LightBin) {
    foreach ($candidate in @(
        (Join-Path $RepoRoot "target/release/light$exeExt"),
        (Join-Path $RepoRoot "target/debug/light$exeExt")
    )) {
        if (Test-Path $candidate) { $LightBin = $candidate; break }
    }
}
if (-not $LightBin -or -not (Test-Path $LightBin)) {
    Log "light binary not found; building: cargo build -p light --release"
    & cargo build -p light --release
    if ($LASTEXITCODE -ne 0) { Log "FAIL build light"; exit 1 }
    $LightBin = Join-Path $RepoRoot "target/release/light$exeExt"
}

$depMap = @{
    "light-fw"                      = "crates/light-fw"
    "light-fw-element-form"        = "crates/light-element-form"
    "light-fw-behavior-validation" = "crates/light-behavior-validation"
    "light-fw-core"               = "crates/light-core"
}

function Patch-CargoToml {
    param([string]$ManifestPath, [string]$Root)
    $lines = Get-Content -LiteralPath $ManifestPath
    $out = @()
    foreach ($line in $lines) {
        $matched = $false
        foreach ($name in $depMap.Keys) {
            if ($line -match "^\s*$([regex]::Escape($name))\s*=\s*(.+)$") {
                # Single capture group: $Matches[1] is the value after '='.
                # ($Matches[2] does not exist — using it dropped features.)
                $rest = $Matches[1]
                $features = ""
                $defaultFeatures = ""
                if ($rest -match 'features\s*=\s*(\[[^\]]*\])') { $features = $Matches[1] }
                if ($rest -match 'default-features\s*=\s*(true|false)') { $defaultFeatures = $Matches[1] }
                $absPath = [System.IO.Path]::GetFullPath((Join-Path $Root $depMap[$name])).Replace('\', '/')
                $parts = @('path = "' + $absPath + '"')
                if ($features) { $parts += "features = $features" }
                if ($defaultFeatures) { $parts += "default-features = $defaultFeatures" }
                $newLine = "$name = { $($parts -join ', ') }"
                # Self-check: never silently drop requested features/default-features.
                if ($features -and $newLine -notmatch [regex]::Escape($features)) {
                    throw "Patch-CargoToml dropped features $features for $name in $ManifestPath"
                }
                if ($defaultFeatures -and $newLine -notmatch "default-features\s*=\s*$([regex]::Escape($defaultFeatures))") {
                    throw "Patch-CargoToml dropped default-features=$defaultFeatures for $name in $ManifestPath"
                }
                $out += $newLine
                $matched = $true
                break
            }
        }
        if (-not $matched) { $out += $line }
    }
    Set-Content -LiteralPath $ManifestPath -Value $out -Encoding utf8
}

$cases = @(
    @{ Name = "counter";               Args = @("--template", "counter") },
    @{ Name = "todo";                 Args = @("--template", "todo") },
    @{ Name = "calculator";           Args = @("--template", "calculator") },
    @{ Name = "default";             Args = @() },
    @{ Name = "minimal";             Args = @("--minimal") },
    @{ Name = "headless";            Args = @("--headless") },
    @{ Name = "with-form-validation"; Args = @("--with", "form", "--with", "validation") }
)

$results = @()
foreach ($case in $cases) {
    $projectDir = Join-Path $WorkDir $case.Name
    Log "=== $($case.Name): light init $($case.Name) $($case.Args -join ' ')"
    $initLog = Join-Path $WorkDir "$($case.Name).init.log"
    # Redirect (no pipeline): $LASTEXITCODE is the init exit code, not Tee-Object's.
    & $LightBin init $case.Name --path $projectDir @($case.Args) *> $initLog
    $initExit = $LASTEXITCODE
    Get-Content -LiteralPath $initLog | ForEach-Object { Write-Host $_ }
    if ($initExit -ne 0) {
        Log "FAIL $($case.Name): light init exit=$initExit"
        $results += [pscustomobject]@{ Name = $case.Name; Status = "FAIL (init)" }
        continue
    }
    $manifest = Join-Path $projectDir "Cargo.toml"
    if (-not (Test-Path $manifest)) {
        Log "FAIL $($case.Name): Cargo.toml missing"
        $results += [pscustomobject]@{ Name = $case.Name; Status = "FAIL (no Cargo.toml)" }
        continue
    }
    Patch-CargoToml -ManifestPath $manifest -Root $RepoRoot
    foreach ($patchedLine in (Get-Content -LiteralPath $manifest)) {
        foreach ($depName in $depMap.Keys) {
            if ($patchedLine -match "^\s*$([regex]::Escape($depName))\s*=") {
                Log "patched dep: $patchedLine"
                break
            }
        }
    }
    if ($case.Name -eq "with-form-validation") {
        $patchedText = Get-Content -LiteralPath $manifest -Raw
        if ($patchedText -notmatch 'light-fw\s*=\s*\{[^}]*features\s*=\s*\[\s*"elements-form"\s*,\s*"validation"\s*\]') {
            Log "FAIL with-form-validation: patched light-fw line lost features"
            $results += [pscustomobject]@{ Name = $case.Name; Status = "FAIL (patch dropped features)" }
            continue
        }
        if ($patchedText -notmatch 'light-fw-element-form\s*=\s*\{[^}]*path\s*=' -or
            $patchedText -notmatch 'light-fw-behavior-validation\s*=\s*\{[^}]*path\s*=') {
            Log "FAIL with-form-validation: component path deps missing after patch"
            $results += [pscustomobject]@{ Name = $case.Name; Status = "FAIL (patch)" }
            continue
        }
    }
    $checkLog = Join-Path $WorkDir "$($case.Name).check.log"
    Log "=== $($case.Name): cargo check --offline"
    & cargo check --manifest-path $manifest --offline *> $checkLog
    $offlineExit = $LASTEXITCODE
    if ($offlineExit -ne 0) {
        Log "=== $($case.Name): cargo check --offline failed (exit=$offlineExit); retry without --offline"
        & cargo check --manifest-path $manifest >> $checkLog
        $exit = $LASTEXITCODE
        if ($exit -ne 0) {
            Log "FAIL $($case.Name): cargo check exit=$exit (see $checkLog)"
            $results += [pscustomobject]@{ Name = $case.Name; Status = "FAIL (check)" }
        } else {
            Log "PASS $($case.Name) (online fallback)"
            $results += [pscustomobject]@{ Name = $case.Name; Status = "PASS (online fallback)" }
        }
    } else {
        Log "PASS $($case.Name)"
        $results += [pscustomobject]@{ Name = $case.Name; Status = "PASS (offline)" }
    }
}

Log "=== Summary"
foreach ($r in $results) { Log "$($r.Status): $($r.Name)" }
$failed = $results | Where-Object { $_.Status -like "FAIL*" }
if ($failed) {
    Log "FAILED: $($failed.Count) template(s)"
    exit 1
}
Log "All init templates PASS."
exit 0
