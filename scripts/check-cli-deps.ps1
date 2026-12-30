# Проверка crate-бюджета минимального `light` (`--no-default-features`) и
# матрицы Cargo-фич CLI. Запуск из корня репозитория:
#     pwsh scripts/check-cli-deps.ps1 [-MaxCrates 60] [-RepoRoot <path>] [-LogFile <path>]
#
# Unique crates are counted from `cargo tree --edges normal --prefix none`:
# first token of each line (crate name), root `light` included.
# Fails (exit 1) if the minimal count exceeds -MaxCrates or any check fails.

param(
    [int]$MaxCrates = 60,
    [string]$RepoRoot = "",
    [string]$LogFile = ""
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

if ($RepoRoot -eq "") {
    $RepoRoot = Split-Path -Parent $PSScriptRoot
}
if ($LogFile -eq "") {
    # Default log under target/temp/ (gitignored, no repo pollution).
    $LogFile = Join-Path $RepoRoot "target/temp/check-cli-deps.log"
}
$logDir = Split-Path -Parent $LogFile
if ($logDir -and !(Test-Path $logDir)) {
    New-Item -ItemType Directory -Force -Path $logDir | Out-Null
}
$logLines = @()

function Add-Log {
    param([string]$Message)
    Write-Host $Message
    $script:logLines += $Message
}

function Run-CargoCheck {
    param([string]$Label, [string[]]$CargoArgs)
    Add-Log "==> cargo check $Label : cargo check -p light $($CargoArgs -join ' ')"
    & cargo check -p light @CargoArgs 2>&1 | Tee-Object -Variable checkOut | Out-Null
    if ($LASTEXITCODE -ne 0) {
        Add-Log "FAIL: cargo check $Label exited $LASTEXITCODE"
        Add-Log (($checkOut | Select-Object -Last 20 | ForEach-Object { "$_" }) -join "`n")
        return $false
    }
    Add-Log "PASS: cargo check $Label (exit 0)"
    return $true
}

Push-Location $RepoRoot
try {
    # --- Budget: minimal tree ---
    Add-Log "==> cargo tree -p light --no-default-features --edges normal --prefix none"
    # Stderr (warnings) must not pollute the tree parse: discard it, keep exit code.
    $tree = & cargo tree -p light --no-default-features --edges normal --prefix none 2>$null
    if ($LASTEXITCODE -ne 0) {
        Add-Log "FAIL: cargo tree exited $LASTEXITCODE"
        exit 1
    }
    # Defensive: only string lines (in case a future capture yields ErrorRecords).
    $names = @($tree | Where-Object { $_ -is [string] -and $_ -ne "" } | ForEach-Object { $_.Split("`t")[0].Split(" ")[0] } | Where-Object { $_ } | Sort-Object -Unique)
    $count = $names.Count
    Add-Log "Unique crates (light --no-default-features, root included): $count (max $MaxCrates)"
    Add-Log "Crates: $($names -join ', ')"
    $budgetOk = $count -le $MaxCrates

    # --- Feature matrix ---
    $matrix = @(
        @{ Label = "no-default-features"; CargoArgs = @("--no-default-features") },
        @{ Label = "network"; CargoArgs = @("--no-default-features", "--features", "network") },
        @{ Label = "dev"; CargoArgs = @("--no-default-features", "--features", "dev") },
        @{ Label = "devtools-web"; CargoArgs = @("--no-default-features", "--features", "devtools-web") },
        @{ Label = "tui"; CargoArgs = @("--no-default-features", "--features", "tui") },
        @{ Label = "archive"; CargoArgs = @("--no-default-features", "--features", "archive") },
        @{ Label = "signature"; CargoArgs = @("--no-default-features", "--features", "signature") },
        @{ Label = "archive+signature"; CargoArgs = @("--no-default-features", "--features", "archive", "--features", "signature") },
        @{ Label = "cli-core no-default-features"; CargoArgs = @("--no-default-features") }
    )
    $allOk = $budgetOk
    foreach ($entry in $matrix) {
        if ($entry.Label -eq "cli-core no-default-features") {
            Add-Log "==> cargo check -p light-fw-cli-core --no-default-features"
            & cargo check -p light-fw-cli-core --no-default-features 2>&1 | Out-Null
            if ($LASTEXITCODE -ne 0) {
                Add-Log "FAIL: cli-core check exited $LASTEXITCODE"
                $allOk = $false
            } else {
                Add-Log "PASS: cli-core no-default-features (exit 0)"
            }
        } elseif (!(Run-CargoCheck $entry.Label $entry.CargoArgs)) {
            $allOk = $false
        }
    }

    if ($budgetOk) {
        Add-Log "PASS: budget $count <= $MaxCrates"
    } else {
        $top = if ($names) { $names | Select-Object -First 20 | Join-String ', ' } else { 'none' }
        Add-Log "FAIL: budget $count > $MaxCrates (top contributors: $top)"
    }

    $logLines | Set-Content -Path $LogFile -Encoding UTF8
    if ($allOk) {
        Add-Log "PASS: CLI budget and feature matrix green."
        exit 0
    }
    Add-Log "FAIL: CLI budget / feature matrix failed."
    exit 1
} finally {
    Pop-Location
}
