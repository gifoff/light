# Проверка примеров команд `light` в документации и байтовой синхронности шаблонов.
# Запуск из корня репозитория (pwsh 7, Windows/Linux/macOS):
#     pwsh scripts/check-docs-examples.ps1
# Бинарник `light` ищется в target/release, затем target/debug; иначе ошибка
# (скрипт не собирает и не ходит в сеть). Проверяет, что
# assets/templates/{cli,quickstart}.md побайтно совпадают с docs/*.md, и что
# каждая команда `light <subcommand>` из fenced shell-блоков известных файлов
# существует в `light --help` и `light <subcommand> --help` выходит 0.
# При любом провале — non-zero и лог. По умолчанию лог — target/temp/.

param(
    [string]$LightBin = $env:LIGHT_BIN,
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [string]$LogFile = ""
)
$ErrorActionPreference = "Continue"
$env:CARGO_BUILD_JOBS = $env:CARGO_BUILD_JOBS
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = "2" }

if (-not $LogFile) {
    $stamp = Get-Date -Format "yyyyMMdd_HHmmss"
    $LogFile = Join-Path $RepoRoot "target/temp/docs-examples-$stamp/results.log"
}
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $LogFile) | Out-Null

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
    Log "FAIL: light binary not found (looked in target/release and target/debug); build it first"
    exit 1
}

$failed = @()

# --- Byte sync: templates vs docs ---
foreach ($pair in @(
    @{ Template = "crates/light-cli-core/assets/templates/cli.md"; Doc = "docs/cli.md" },
    @{ Template = "crates/light-cli-core/assets/templates/quickstart.md"; Doc = "docs/quickstart.md" }
)) {
    $tPath = Join-Path $RepoRoot $pair.Template
    $dPath = Join-Path $RepoRoot $pair.Doc
    if (-not (Test-Path $tPath) -or -not (Test-Path $dPath)) {
        Log "FAIL sync: missing $($pair.Template) or $($pair.Doc)"
        $failed += "sync $($pair.Template)"
        continue
    }
    $tBytes = [System.IO.File]::ReadAllBytes($tPath)
    $dBytes = [System.IO.File]::ReadAllBytes($dPath)
    if ($tBytes.Length -ne $dBytes.Length -or
        -not ([System.Linq.Enumerable]::SequenceEqual($tBytes, $dBytes))) {
        Log "FAIL sync: $($pair.Template) bytes != $($pair.Doc) bytes"
        $failed += "sync $($pair.Template)"
    } else {
        Log "PASS sync: $($pair.Template) == $($pair.Doc) ($($tBytes.Length) bytes)"
    }
}

# --- Top-level commands from `light --help` ---
$helpOutput = & $LightBin --help 2>&1 | Out-String
$topCommands = @()
foreach ($line in ($helpOutput -split "`n")) {
    if ($line -match '^\s{2,}(\S+)\s{2,}') { $topCommands += $Matches[1] }
}
Log "top-level commands: $($topCommands -join ', ')"

$shellLangs = @("", "sh", "bash", "shell", "powershell", "ps1", "console", "text")

function Get-LightSubcommands {
    param([string]$Path)
    $commands = @()
    $inFence = $false
    $lang = ""
    foreach ($raw in (Get-Content -LiteralPath $Path)) {
        $line = $raw.Trim()
        if ($line -match '^```(.*)$') {
            if (-not $inFence) {
                $inFence = $true
                $lang = $Matches[1].Trim().ToLower()
            } else {
                $inFence = $false
                $lang = ""
            }
            continue
        }
        if (-not $inFence -or $lang -notin $shellLangs) { continue }
        if ($line.StartsWith("#") -or $line.StartsWith('$')) { continue }
        if (-not $line.StartsWith("light ")) { continue }
        $parts = $line -split '\s+'
        if ($parts.Count -lt 2) { continue }
        $token = $parts[1]
        if ($token.StartsWith("-")) { continue }
        $commands += $token
    }
    return $commands
}

$files = @(
    "docs/cli.md", "docs/quickstart.md", "AGENTS.md",
    "crates/light-cli-core/assets/templates/cli.md",
    "crates/light-cli-core/assets/templates/quickstart.md",
    "crates/light-cli-core/assets/templates/agents-core.md",
    "crates/light-cli-core/assets/templates/agents-devtools.md"
)

$allUnique = [System.Collections.Generic.HashSet[string]]::new()
$totalCount = 0
foreach ($rel in $files) {
    $path = Join-Path $RepoRoot $rel
    if (-not (Test-Path $path)) {
        Log "FAIL: file not found: $rel"
        $failed += "missing $rel"
        continue
    }
    $cmds = @(Get-LightSubcommands -Path $path)
    $uniq = @($cmds | Sort-Object -Unique)
    $totalCount += $cmds.Count
    foreach ($u in $uniq) { $allUnique.Add($u) | Out-Null }
    Log "file ${rel}: $($cmds.Count) command(s), unique: $($uniq -join ', ')"
    foreach ($token in $uniq) {
        if ($token -notin $topCommands) {
            Log "FAIL unknown subcommand in ${rel}: light $token"
            $failed += "${rel}: unknown $token"
            continue
        }
        & $LightBin $token --help *> $null
        if ($LASTEXITCODE -ne 0) {
            Log "FAIL help exit=$LASTEXITCODE for light $token (in $rel)"
            $failed += "${rel}: help $token"
        }
    }
}

Log "total light commands scanned: $totalCount; unique subcommands: $(($allUnique | Sort-Object) -join ', ')"

if ($failed.Count -gt 0) {
    Log "FAILED: $($failed.Count) problem(s): $($failed -join '; ')"
    exit 1
}
Log "PASS (docs examples: $totalCount commands, $(($allUnique | Sort-Object).Count) unique subcommands)"
exit 0

