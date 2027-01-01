<#
  PHASE C (0.23.0): E2E-раннер метрик производительности (DevTools SNAPSHOT + Web UI).

  Запускает examples/data-table фоново (`light dev --agent --detach`, Web UI
  включён) и проверяет через `light devtools` + HTTP:
  - M1: метрики присутствуют в SNAPSHOT (count >= 1, frame_ms.count >= 1);
  - M2: клик -> click_ms.count +1, click_to_frame_ms.count +>=1,
    state.selected=r0003/clicks=1 (M2.4) и 01-baseline != 02-after-click по SHA256 (M2.5);
  - M3: простоя 2.5 с -> fps == 0, idle_ms > 2000, frame_ms.count стабилен;
  - M4: Web UI HTML (все id метрик) + /api/state JSON с metrics + /api/tree непустое;
  - M5: регрессия PING/TREE/LAYOUT/state;
  - M6: флаги CLI state/tree неизменены (metrics — аддитивное поле).

  Пишет verify/0.23.0-C/metrics/{e2e.log,summary.md,shots/} и завершается exit 1
  при любом FAIL.

  Запуск:
      pwsh -NoProfile -File scripts/e2e-devtools-metrics.ps1
      pwsh -NoProfile -File scripts/e2e-devtools-metrics.ps1 -KeepOpen
      pwsh -NoProfile -File scripts/e2e-devtools-metrics.ps1 -LightBin C:\path\to\light.exe

  ВАЖНО (запуск): `light dev --detach` пересоздаёт себя в фоне; дочерний
  процесс наследует write-end пайпа stdout родителя (Windows), поэтому захват
  stdout через `& cmd 2>&1` вешается до остановки приложения. Запуск делаем
  через Start-Process с перенаправлением stdout/stderr в файлы и опрашиваем
  файл на первую JSON-строку (начинается с `{`).
#>
param(
    [string]$LightBin = "",
    [string]$OutDir = "",
    [int]$TimeoutSec = 300,
    [switch]$KeepOpen
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

# Корень репозитория — от $PSScriptRoot (никаких хардкодов C:\dev\...).
$root = Split-Path $PSScriptRoot -Parent

# TEMP/TMP для MSVC-линкера (LNK1104 / OS error 5): до любых native-вызовов.
$env:TEMP = Join-Path $root "target\tmp"
$env:TMP  = $env:TEMP
New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null

# --- Резолв бинарника light.exe --- (exit 2 — до создания артефактов)
if (-not $LightBin) {
    $LightBin = Join-Path $root "target\release\light.exe"
    if (-not (Test-Path $LightBin)) {
        $LightBin = Join-Path $root "target\debug\light.exe"
    }
}
if (-not (Test-Path $LightBin)) {
    Write-Host "Ошибка: light.exe не найден. Соберите ``cargo build --release -p light``"
    exit 2
}

$example = Join-Path $root "examples\data-table"
if (-not (Test-Path $example)) {
    Write-Host "Ошибка: каталог примера не найден: $example"
    exit 2
}
$lightLastWrite = (Get-Item $LightBin).LastWriteTime

# Абсолютный каталог артефактов — вычисляем ДО Push-Location.
$defaultOut = Join-Path $root "verify\0.23.0-C\metrics"
$out = if ($OutDir) { $OutDir } else { $defaultOut }
$out = [System.IO.Path]::GetFullPath($out)
New-Item -ItemType Directory -Force -Path $out | Out-Null
$logs = Join-Path $out "logs"
New-Item -ItemType Directory -Force -Path $logs | Out-Null
$shots = Join-Path $out "shots"
New-Item -ItemType Directory -Force -Path $shots | Out-Null
$e2eLog = Join-Path $out "e2e.log"
$launchOut = Join-Path $out "launch.out"
$launchErr = Join-Path $out "launch.err"
$summaryPath = Join-Path $out "summary.md"

# D4: чистка старых артефактов — они не должны выглядеть как доказательство
# нового прогона, а logs/ не должен расти до сотен файлов.
Get-ChildItem -Path $shots -Filter *.png -ErrorAction SilentlyContinue | Remove-Item -Force
Get-ChildItem -Path $logs -ErrorAction SilentlyContinue | Remove-Item -Force
if (Test-Path $e2eLog) { Remove-Item $e2eLog -Force }
if (Test-Path $launchOut) { Remove-Item $launchOut -Force }
if (Test-Path $launchErr) { Remove-Item $launchErr -Force }
if (Test-Path $summaryPath) { Remove-Item $summaryPath -Force }

# --- Глобальное состояние ---
$script:FailCount = 0
$script:PassCount = 0
$script:Checks = @()
$script:LogCount = 0
# Порог: PASS только если прогонён минимум N проверок (защита от «PASS (0/0)»).
$script:MinChecks = 20
$script:Notes = @(
    "0.23.0 Phase C: Web UI (SSE-поллер) шлёт TREE каждые 500 мс; read-only команды не запрашивают redraw (T3b), поэтому в простое fps == 0 и frame_ms.count стабилен."
)
$script:Screenshots = @()
$script:LightPort = $null
$script:WebPort = $null
$script:LightPid = $null
$script:LightLog = $null
$script:ExitCode = 0
$script:Launched = $false
$script:LaunchedOk = $false
$script:LaunchReason = ""
$script:LaunchTail = @()

# --- Хелперы ---

# Объединяет вывод native-команды (массив/строка/ErrorRecord) в одну строку.
function Join-Output {
    param([object]$In)
    if ($null -eq $In) { return "" }
    if ($In -is [array]) { return ($In | ForEach-Object { [string]$_ }) -join "`n" }
    return [string]$In
}

# Read-Log-File: читает лог-файл с общим доступом (FileShare.ReadWrite).
function Read-Log-File {
    param([string]$Path, [int]$Attempts = 5)
    for ($i = 0; $i -lt $Attempts; $i++) {
        try {
            $fs = [System.IO.File]::Open($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
            $reader = [System.IO.StreamReader]::new($fs, [System.Text.Encoding]::UTF8)
            $content = $reader.ReadToEnd()
            $reader.Close()
            $fs.Close()
            return $content
        } catch {
            if ($i -lt ($Attempts - 1)) { Start-Sleep -Milliseconds 500 } else { throw }
        }
    }
    return ""
}

# Out-Log: печатает в консоль и дописывает в e2e.log.
function Out-Log {
    param([string]$Msg)
    Write-Host $Msg
    Add-Content -Path $e2eLog -Value $Msg -Encoding UTF8
}

# Invoke-Dt: выполняет команду devtools, логирует «команда -> сырой ответ»
# в $out/logs/<NN>-<name>.txt и возвращает сырой вывод.
function Invoke-Dt {
    param([string]$Cmd, [string[]]$SubArgs, [string]$Name)
    $script:LogCount++
    $logFile = Join-Path $logs ("{0:00}-{1}.txt" -f ($script:LogCount, $Name))
    $fullArgs = @($SubArgs) + @("--json", "--port", $script:LightPort)
    $raw = & $LightBin devtools $Cmd @fullArgs 2>&1
    $raw = Join-Output $raw
    [System.IO.File]::WriteAllText(
        $logFile,
        ("DEVTOOLS " + ($fullArgs -join " ")) + "`n" + $raw + "`n",
        [System.Text.Encoding]::UTF8)
    return $raw
}

# Get-Snapshot: возвращает корень снимка (JSON) из команды `state` (SNAPSHOT).
# SNAPSHOT обрабатывается локально сервером (без UI-потока) — не влияет на кадры.
function Get-Snapshot {
    $raw = Invoke-Dt "state" @() "state"
    $raw = Join-Output $raw
    if (-not $raw) { return $null }
    try { return (ConvertFrom-Json $raw) } catch { return $null }
}

# Get-Metrics: возвращает объект .metrics из снимка (или $null).
function Get-Metrics {
    $snap = Get-Snapshot
    if ($null -eq $snap) { return $null }
    if ($null -eq $snap.metrics) { return $null }
    return $snap.metrics
}

# Get-Count: безопасное чтение счётчика метрики (0 при отсутствии).
function Get-Count {
    param([object]$Obj)
    if ($null -eq $Obj) { return 0 }
    try { return [long]$Obj.count } catch { return 0 }
}

# Get-Tree: возвращает корень дерева (JSON) из команды `tree`.
function Get-Tree {
    $raw = Invoke-Dt "tree" @() "tree"
    try {
        return (ConvertFrom-Json (Join-Output $raw))
    } catch {
        return $null
    }
}

# Get-ByKey: рекурсивно ищет первый узел по ключу в дереве.
function Get-ByKey {
    param([object]$Node, [string]$Key)
    if ($null -eq $Node) { return $null }
    if ($Node.key -and $Node.key -eq $Key) { return $Node }
    if ($Node.children) {
        foreach ($child in $Node.children) {
            $r = Get-ByKey $child $Key
            if ($r) { return $r }
        }
    }
    return $null
}

# Record-Check: записывает строку проверки в summary и консоль.
function Record-Check {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual, [bool]$Ok)
    $a = [string]$Actual
    $e = [string]$Expected
    $status = if ($Ok) { "PASS" } else { "FAIL" }
    if ($Ok) { $script:PassCount++ } else { $script:FailCount++ }
    $script:Checks += [pscustomobject]@{ Step = $Step; Name = $Name; Expected = $e; Actual = $a; Status = $status }
    Out-Log ("CHECK [" + $status + "] " + $Step + " " + $Name + " (actual=" + $a + " expected=" + $e + ")")
}

# Check: сравнение с приведением типов (bool/int/string).
function Check {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = $false
    if ($Expected -is [bool]) {
        $ok = ([bool]$Actual) -eq $Expected
    } elseif ($Expected -is [int] -or $Expected -is [long]) {
        $ok = ([long]$Actual) -eq ([long]$Expected)
    } else {
        $ok = ([string]$Actual) -eq ([string]$Expected)
    }
    Record-Check $Step $Name $Expected $Actual $ok
}

function Check-Contains {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = ([string]$Actual -like "*$([string]$Expected)*")
    Record-Check $Step $Name $Expected $Actual $ok
}

function Check-Ge {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = ([long]$Actual) -ge ([long]$Expected)
    Record-Check $Step $Name $Expected $Actual $ok
}

function Check-Gt {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = ([double]$Actual) -gt ([double]$Expected)
    Record-Check $Step $Name $Expected $Actual $ok
}

# Shot: делает скриншот в $shots/<Name>.png и проверяет размер > 10 КБ.
function Shot {
    param([string]$Name, [string]$Description = "")
    $path = Join-Path $shots "$Name.png"
    $raw = Invoke-Dt "shot" @("--path", $path) "shot-$Name"
    if (Test-Path $path) {
        $size = (Get-Item $path).Length
        if ($size -gt 10240) {
            Out-Log ("CHECK [PASS] " + $Name + " (" + $size + " bytes > 10KB)")
            $script:PassCount++
            $script:Checks += [pscustomobject]@{ Step = $Name; Name = "screenshot > 10KB"; Expected = ">10KB"; Actual = "$size bytes"; Status = "PASS" }
            $script:Screenshots += [pscustomobject]@{ Name = $Name; Path = $path; Description = $Description }
        } else {
            Out-Log ("CHECK [FAIL] " + $Name + " (" + $size + " bytes <= 10KB)")
            $script:FailCount++
            $script:Checks += [pscustomobject]@{ Step = $Name; Name = "screenshot > 10KB"; Expected = ">10KB"; Actual = "$size bytes"; Status = "FAIL" }
        }
    } else {
        Out-Log ("CHECK [FAIL] " + $Name + " (file not created: " + $path + ")")
        $script:FailCount++
        $script:Checks += [pscustomobject]@{ Step = $Name; Name = "screenshot exists"; Expected = "created"; Actual = "missing"; Status = "FAIL" }
    }
}

# Get-Web: GET-запрос, возвращает тело как строку (UTF-8).
function Get-Web {
    param([string]$Url)
    $wc = [System.Net.WebClient]::new()
    try {
        return $wc.DownloadString($Url)
    } finally {
        $wc.Dispose()
    }
}

# Get-WebWithRetry: GET с повторами (web UI поднимается не мгновенно).
function Get-WebWithRetry {
    param([string]$Url, [int]$Attempts = 10)
    for ($i = 0; $i -lt $Attempts; $i++) {
        try {
            $res = Get-Web $Url
            if ($res -and $res.Length -gt 0) { return $res }
        } catch { }
        Start-Sleep -Milliseconds 300
    }
    return $null
}

# Invoke-Devtools-Tcp: отправляет команду по сырому TCP (newline-delimited) и
# возвращает строковый ответ. Для PING — CLI-подкоманды нет, а сервер отвечает
# на `PING\n` строкой `PONG\n`.
function Invoke-Devtools-Tcp {
    param([string]$Command, [int]$Port, [string]$Name)
    $script:LogCount++
    $logFile = Join-Path $logs ("{0:00}-{1}.txt" -f ($script:LogCount, $Name))
    $client = $null
    try {
        $client = [System.Net.Sockets.TcpClient]::new()
        $client.ReceiveTimeout = 5000
        $client.Connect("127.0.0.1", $Port)
        $stream = $client.GetStream()
        $writer = [System.IO.StreamWriter]::new($stream)
        $writer.WriteLine($Command)
        $writer.Flush()
        $reader = [System.IO.StreamReader]::new($stream)
        $line = $reader.ReadLine()
        $raw = if ($null -ne $line) { $line } else { "" }
        [System.IO.File]::WriteAllText($logFile, ("DEVTOOLS-RAW " + $Command + "`n" + $raw + "`n"), [System.Text.Encoding]::UTF8)
        return $raw
    } catch {
        $raw = "error: " + $_.Exception.Message
        [System.IO.File]::WriteAllText($logFile, ("DEVTOOLS-RAW " + $Command + "`n" + $raw + "`n"), [System.Text.Encoding]::UTF8)
        return $raw
    } finally {
        if ($null -ne $client) { $client.Dispose() }
    }
}

# Test-PortFree: true если порт свободен (соединение отклонено).
function Test-PortFree {
    param([int]$Port)
    $client = [System.Net.Sockets.TcpClient]::new()
    try {
        $client.Connect("127.0.0.1", $Port)
        return $false
    } catch {
        return $true
    } finally {
        $client.Dispose()
    }
}

# Find-PortBusy: сканирует вывод запуска на «порт <N> занят ... (pid ...)».
function Find-PortBusy {
    param([string]$Text)
    $pattern = 'порт (\d+) занят.*\(pid (?:Some\((\d+)\)|(\d+)|None)\)'
    $matches = [regex]::Matches($Text, $pattern)
    if ($matches.Count -gt 0) {
        $m = $matches[$matches.Count - 1]
        $busyPid = if ($m.Groups[2].Value -ne '') { $m.Groups[2].Value } elseif ($m.Groups[3].Value -ne '') { $m.Groups[3].Value } else { 'unknown' }
        return [pscustomobject]@{ Port = [int]$m.Groups[1].Value; Pid = $busyPid }
    }
    return $null
}

# Stop-Failed-Launch: после неудачного запуска останавливает супервизор.
function Stop-Failed-Launch {
    param([int]$SupPid = 0, [int]$Port = 9229)
    Out-Log ("=== Launch failed; stopping supervisor (pid=" + $SupPid + ") ===")
    try { & $LightBin dev --stop 2>&1 | ForEach-Object { Out-Log $_ } } catch { }
    if ($SupPid -gt 0) {
        $deadline = (Get-Date).AddSeconds(5)
        while ((Get-Date) -lt $deadline) {
            if (-not (Get-Process -Id $SupPid -ErrorAction SilentlyContinue)) { break }
            Start-Sleep -Milliseconds 250
        }
        if (Get-Process -Id $SupPid -ErrorAction SilentlyContinue) {
            Out-Log ("Supervisor still alive, force killing (pid=" + $SupPid + ")")
            Stop-Process -Id $SupPid -Force -ErrorAction SilentlyContinue
        }
    }
    if (Test-PortFree $Port) {
        Record-Check "0.0" "port free" "free" "free" $true
    } else {
        $lightAlive = $false
        if ($SupPid -gt 0) { $lightAlive = [bool](Get-Process -Id $SupPid -ErrorAction SilentlyContinue) }
        if ($lightAlive) {
            Record-Check "0.0" "port free" "free" ("in use (light pid=" + $SupPid + ")") $false
        } else {
            Record-Check "0.0" "port free" "free" "foreign process (not light)" $true
            $script:Notes += "0.0: порт $Port занят чужим процессом — остановите его вручную (не процесс Light)"
        }
    }
}

# Stop-App: останавливает приложение (идемпотентно) и проверяет процесс/порт.
function Stop-App {
    Out-Log "=== Stop: light dev --stop ==="
    try {
        & $LightBin dev --stop 2>&1 | ForEach-Object { Out-Log $_ }
    } catch {
        Out-Log ("dev --stop: " + $_.Exception.Message)
    }
    try {
        & $LightBin devtools session stop 2>&1 | ForEach-Object { Out-Log $_ }
    } catch { }
    Stop-Process -Id $script:LightPid -Force -ErrorAction SilentlyContinue
    if (Get-Process -Id $script:LightPid -ErrorAction SilentlyContinue) {
        Out-Log ("CHECK [FAIL] 17.4 process stopped (pid=" + $script:LightPid + " still running)")
        $script:FailCount++
        $script:Checks += [pscustomobject]@{ Step = "17.4"; Name = "process stopped"; Expected = "stopped"; Actual = "running"; Status = "FAIL" }
    } else {
        Out-Log ("CHECK [PASS] 17.4 process stopped (pid=" + $script:LightPid + ")")
        $script:PassCount++
        $script:Checks += [pscustomobject]@{ Step = "17.4"; Name = "process stopped"; Expected = "stopped"; Actual = "stopped"; Status = "PASS" }
    }
    if (Test-PortFree $script:LightPort) {
        Out-Log ("CHECK [PASS] 17.5 port free (port=" + $script:LightPort + ")")
        $script:PassCount++
        $script:Checks += [pscustomobject]@{ Step = "17.5"; Name = "port free"; Expected = "free"; Actual = "free"; Status = "PASS" }
    } else {
        Out-Log ("CHECK [FAIL] 17.5 port free (port=" + $script:LightPort + " still in use)")
        $script:FailCount++
        $script:Checks += [pscustomobject]@{ Step = "17.5"; Name = "port free"; Expected = "free"; Actual = "in use"; Status = "FAIL" }
    }
}

# Write-Summary: пишет verify/0.23.0-C/metrics/summary.md.
function Write-Summary {
    $summaryPath = Join-Path $out "summary.md"
    $lines = @()
    $lines += "# E2E devtools metrics (0.23.0 Phase C) — " + [System.DateTime]::UtcNow.ToString("yyyy-MM-dd HH:mm:ss")
    $lines += ""
    $lines += "- Команда: ``pwsh -NoProfile -File scripts/e2e-devtools-metrics.ps1``"
    $lines += "- Light: ``" + $LightBin + "`` (LastWriteTime: " + $lightLastWrite + "), порт: " + $script:LightPort + ", web: " + $script:WebPort + ", PID: " + $script:LightPid
    $launchStatus = if ($script:LaunchedOk) { "ok" } else { "failed" }
    if ($script:LaunchReason) {
        $lines += "- launch: " + $launchStatus + " (причина: " + $script:LaunchReason + ")"
    } else {
        $lines += "- launch: " + $launchStatus
    }
    # D1: PASS только если приложение запустилось, нет FAIL и проверок достатково.
    $total = $script:PassCount + $script:FailCount
    if ($script:FailCount -gt 0) {
        $lines += "- Итог: **FAIL** (" + $script:FailCount + "/" + $total + ")"
    } elseif ($script:LaunchedOk -and $script:PassCount -ge $script:MinChecks) {
        $lines += "- Итог: **PASS** (" + $script:PassCount + "/" + $total + ")"
    } else {
        $lines += "- Итог: **НЕ ПРОВЕРЕНО** (" + $total + " проверок)"
    }
    $lines += ""
    $lines += "| # | Проверка | Ожидание | Факт | Статус |"
    $lines += "|---|----------|----------|------|--------|"
    foreach ($c in $script:Checks) {
        $lines += ("| " + $c.Step + " | " + $c.Name + " | " + $c.Expected + " | " + $c.Actual + " | " + $c.Status + " |")
    }
    $lines += ""
    $lines += "## Скриншоты"
    if ($script:Screenshots.Count -eq 0) { $lines += "- (нет)" }
    else {
        foreach ($s in $script:Screenshots) {
            $lines += ("- [" + $s.Name + "](shots/" + $s.Name + ".png) — " + $s.Description)
        }
    }
    $lines += ""
    $lines += "## Замечания"
    foreach ($n in $script:Notes) { $lines += "- " + $n }
    $lines += ""
    $lines += "## Лог приложения"
    if ($script:LightLog -and (Test-Path $script:LightLog)) {
        $size = (Get-Item $script:LightLog).Length
        $content = Read-Log-File $script:LightLog
        $bad1 = ([regex]::Matches($content, "runtime-шаблон не разобрался")).Count
        $bad2 = ([regex]::Matches($content, "runtime parse failed")).Count
        $lines += "- Проверено: ``" + $script:LightLog + "`` (размер: " + $size + " байт)"
        $lines += "- совпадений с ``runtime-шаблон не разобрался`` — " + $bad1
        $lines += "- совпадений с ``runtime parse failed`` — " + $bad2
    } else {
        $lines += "- лог не найден: " + $script:LightLog
    }
    if ($script:LaunchTail.Count -gt 0) {
        $lines += ""
        $lines += "## Вывод запуска (последние 20 строк, при сбое запуска)"
        foreach ($l in $script:LaunchTail) { $lines += "- " + $l }
    }
    [System.IO.File]::WriteAllText($summaryPath, ($lines -join "`n") + "`n", [System.Text.Encoding]::UTF8)
    Out-Log ("Summary written to: " + $summaryPath)
}

# --- Главный поток ---
Push-Location $example
Out-Log ("CWD: " + (Get-Location).Path)
Out-Log ("light.exe: " + $LightBin + " (LastWriteTime: " + $lightLastWrite + ")")

# WARN, если любой .rs в crates/ новее бинарника.
$latestSrc = Get-ChildItem -Path (Join-Path $root "crates") -Recurse -Filter *.rs -ErrorAction SilentlyContinue |
    ForEach-Object { $_.LastWriteTime } | Sort-Object -Descending | Select-Object -First 1
if ($latestSrc -and $latestSrc -gt $lightLastWrite) {
    Out-Log ("WARN: бинарник старше исходников crates/ (последний .rs: " + $latestSrc + "). Пересоберите.")
    $script:Notes += "WARN: light.exe старше исходников crates/ (последний .rs: " + $latestSrc + ")"
}

# --- Старт (Start-Process, без пайпа, чтобы не висеть на stdout) ---
try {
    Out-Log "=== Launch: light dev --agent --detach --no-auto-install (Web UI включён) ==="
    Start-Process -FilePath $LightBin -ArgumentList "dev", "--agent", "--detach", "--no-auto-install" `
        -RedirectStandardOutput $launchOut -RedirectStandardError $launchErr -NoNewWindow
    $script:Launched = $true
    Out-Log ("launched (stdout -> " + $launchOut + ")")

    # --- Парсим первую JSON-строку из stdout ---
    $deadline = (Get-Date).AddSeconds(90)
    $line = $null
    while ((Get-Date) -lt $deadline) {
        if (Test-Path $launchOut) {
            $lines = Get-Content $launchOut -Encoding UTF8
            $cand = $lines | Where-Object { $_ -and $_.TrimStart() -like '{*' } | Select-Object -First 1
            if ($cand) { $line = $cand; break }
        }
        Start-Sleep -Milliseconds 300
    }
    if ($line) {
        $j = ConvertFrom-Json $line
        if ($j.ok) {
            $script:LaunchedOk = $true
            $script:LightPort = [int]$j.devtools_port
            $script:WebPort = if ($j.web_port) { [int]$j.web_port } else { $null }
            $script:LightPid = [int]$j.pid
            $logPath = $j.log
            if ($logPath -and -not [System.IO.Path]::IsPathRooted($logPath)) {
                $logPath = Join-Path (Get-Location).Path $logPath
            }
            $script:LightLog = $logPath
            Out-Log ("launch JSON: ok=$($j.ok) pid=$($j.pid) devtools_port=$($j.devtools_port) web_port=$($j.web_port) log=$($j.log)")
        } else {
            Out-Log "launch failed (ok=false). Last 20 lines of launch output:"
            $tail = @()
            if (Test-Path $launchOut) { $tail += (Get-Content $launchOut -Encoding UTF8 | Select-Object -Last 20) }
            if (Test-Path $launchErr) { $tail += (Get-Content $launchErr -Encoding UTF8 | Select-Object -Last 20) }
            foreach ($l in $tail) { Out-Log $l }
            $script:LaunchTail = $tail
            $allText = ""
            if (Test-Path $launchOut) { $allText += (Get-Content $launchOut -Encoding UTF8 -Raw) + "`n" }
            if (Test-Path $launchErr) { $allText += (Get-Content $launchErr -Encoding UTF8 -Raw) }
            $busy = Find-PortBusy $allText
            if ($busy) {
                Out-Log ("PORT BUSY: порт занят процессом " + $busy.Pid)
                $script:LaunchReason = ("порт занят процессом " + $busy.Pid)
                Record-Check "0.0" "port busy" "free" ("порт занят процессом " + $busy.Pid) $false
                $script:ExitCode = 1
                if ($j.pid) { Stop-Failed-Launch ([int]$j.pid) $busy.Port } else { Stop-Failed-Launch 0 $busy.Port }
            } else {
                $lastLine = $tail | Where-Object { $_ } | Select-Object -Last 1
                if (-not $lastLine) { $lastLine = "(no output)" }
                $script:LaunchReason = "launch failed: " + $lastLine
                Record-Check "0.0" "launch failed" "ok" $lastLine $false
                $script:ExitCode = 1
                if ($j.pid) { Stop-Failed-Launch ([int]$j.pid) } else { Stop-Failed-Launch 0 }
            }
        }
    } else {
        Out-Log "NO JSON line found in launch output. Last 20 lines:"
        $tail = @()
        if (Test-Path $launchOut) { $tail += (Get-Content $launchOut -Encoding UTF8 | Select-Object -Last 20) }
        if (Test-Path $launchErr) { $tail += (Get-Content $launchErr -Encoding UTF8 | Select-Object -Last 20) }
        foreach ($l in $tail) { Out-Log $l }
        $script:LaunchTail = $tail
        $allText = ""
        if (Test-Path $launchOut) { $allText += (Get-Content $launchOut -Encoding UTF8 -Raw) + "`n" }
        if (Test-Path $launchErr) { $allText += (Get-Content $launchErr -Encoding UTF8 -Raw) }
        $busy = Find-PortBusy $allText
        if ($busy) {
            Out-Log ("PORT BUSY: порт занят процессом " + $busy.Pid)
            $script:LaunchReason = ("порт занят процессом " + $busy.Pid)
            Record-Check "0.0" "port busy" "free" ("порт занят процессом " + $busy.Pid) $false
            $script:ExitCode = 1
            Stop-Failed-Launch 0 $busy.Port
        } else {
            $lastLine = $tail | Where-Object { $_ } | Select-Object -Last 1
            if (-not $lastLine) { $lastLine = "(no output)" }
            $script:LaunchReason = "no JSON in launch output: " + $lastLine
            Record-Check "0.0" "launch failed" "ok" $lastLine $false
            $script:ExitCode = 1
            Stop-Failed-Launch 0
        }
    }

    if ($script:LaunchedOk) {
        # --- Готовность окна ---
        Out-Log "=== Waiting for app readiness (devtools state) ==="
        $ready = $false
        $start = Get-Date
        $attempt = 0
        while ((Get-Date).Subtract($start).TotalSeconds -lt $TimeoutSec) {
            $attempt++
            # Маркер `filtered` гарантирует, что это наше приложение (data-table).
            $rawState = Invoke-Dt "state" @() "state"
            $rawState = Join-Output $rawState
            if ($rawState -match '"filtered"') { $ready = $true; break }
            if ($attempt % 10 -eq 0) { Out-Log ("waiting... attempt " + $attempt) }
            Start-Sleep -Milliseconds 300
        }
        if (-not $ready) {
            Out-Log ("CHECK [FAIL] app not ready after ${TimeoutSec}s — aborting")
            $script:FailCount++
            $script:Checks += [pscustomobject]@{ Step = "0.0"; Name = "app ready"; Expected = "ready"; Actual = "timeout"; Status = "FAIL" }
            $script:ExitCode = 1
        } else {
            Out-Log ("app ready after " + [math]::Round((Get-Date).Subtract($start).TotalSeconds, 1) + "s")
            Start-Sleep -Milliseconds 1000  # settle: дать кадрам и метрикам осесться

            # --- 0.1. baseline shot ---
            Shot "01-baseline" "initial state (before any action)"

            # --- M1: метрики присутствуют в SNAPSHOT, count >= 1 ---
            $m = Get-Metrics
            $mPresent = ($null -ne $m)
            Record-Check "M1.1" "metrics present in snapshot" $true $mPresent $mPresent
            if ($m) {
                Check-Ge "M1.2" "metrics.count >= 1" 1 $m.count
                Check-Ge "M1.3" "frame_ms.count >= 1" 1 $m.frame_ms.count
                $fps = $m.fps
                $idle = $m.idle_ms
                Record-Check "M1.4" "fps is a number" $true ($null -ne $fps) ($null -ne $fps)
                Record-Check "M1.5" "idle_ms is a number" $true ($null -ne $idle) ($null -ne $idle)
                $subFields = @("fps","idle_ms","frame_ms","diff_ms","layout_ms","click_ms","click_to_frame_ms","count")
                $missing = @()
                foreach ($f in $subFields) {
                    if (($m.PSObject.Properties | Where-Object { $_.Name -eq $f }).Count -eq 0) { $missing += $f }
                }
                if ($missing.Count -eq 0) { $m16Detail = "all present"; $m16Ok = $true }
                else { $m16Detail = "missing: " + ($missing -join ", "); $m16Ok = $false }
                Record-Check "M1.6" "all metric subfields present" "all present" $m16Detail $m16Ok
                # Примерные значения для отчёта (10k строк).
                $script:Notes += "M1: fps=" + $fps + ", idle_ms=" + $idle + ", frame_ms={count=$($m.frame_ms.count),last=$($m.frame_ms.last),avg=$($m.frame_ms.avg),max=$($m.frame_ms.max)}, layout_ms={count=$($m.layout_ms.count),last=$($m.layout_ms.last)}, click_ms={count=$($m.click_ms.count)}, click_to_frame_ms={count=$($m.click_to_frame_ms.count)}, count=$($m.count)"
            } else {
                Check-Ge "M1.2" "metrics.count >= 1" 1 0
                Check-Ge "M1.3" "frame_ms.count >= 1" 1 0
                Record-Check "M1.4" "fps is a number" $true $false $false
                Record-Check "M1.5" "idle_ms is a number" $true $false $false
                Record-Check "M1.6" "all metric subfields present" "all present" "metrics missing" $false
            }

            # --- M2: клик -> click_ms.count +1 и click_to_frame_ms.count +>=1 ---
            $base = Get-Metrics
            $baseClick = Get-Count $base.click_ms
            $baseCtf = Get-Count $base.click_to_frame_ms
            $baseFrame = Get-Count $base.frame_ms
            $raw = Invoke-Dt "click" @("--key", "tbl:users:row-r0003") "click-row-r0003"
            # Ждём кадр после клика (опрос до 3 с; SNAPSHOT локален — не влияет на кадры).
            $after = $null
            $deadline = (Get-Date).AddMilliseconds(3000)
            while ((Get-Date) -lt $deadline) {
                $after = Get-Metrics
                if ($after -and (Get-Count $after.click_to_frame_ms) -gt $baseCtf) { break }
                Start-Sleep -Milliseconds 300
            }
            $afterClick = Get-Count $after.click_ms
            $afterCtf = Get-Count $after.click_to_frame_ms
            $afterFrame = Get-Count $after.frame_ms
            Check "M2.1" "click_ms.count +1" ($baseClick + 1) $afterClick
            Check-Ge "M2.2" "click_to_frame_ms.count +>=1" ($baseCtf + 1) $afterCtf
            Check-Ge "M2.3" "frame_ms.count +>=1" ($baseFrame + 1) $afterFrame
            # M2.4: клик дошёл до обработчика (state.selected / state.clicks),
            # а не только счётчики метрик (record_click пишется даже при handled=false).
            $snapAfter = Get-Snapshot
            $sel = if ($snapAfter) { $snapAfter.state.selected } else { $null }
            $clicks = if ($snapAfter) { $snapAfter.state.clicks } else { $null }
            $m24Ok = ($sel -eq "r0003") -and ([long]$clicks -eq 1)
            Record-Check "M2.4" "click reached handler (state.selected=r0003, state.clicks=1)" "selected=r0003, clicks=1" ("selected=" + $sel + ", clicks=" + $clicks) $m24Ok
            $script:Notes += "M2: click_ms.count " + $baseClick + " -> " + $afterClick + ", click_to_frame_ms.count " + $baseCtf + " -> " + $afterCtf + ", frame_ms.count " + $baseFrame + " -> " + $afterFrame + ", selected=" + $sel + ", clicks=" + $clicks

            # --- screenshot after click ---
            Shot "02-after-click" "after clicking row r0003 (click_ms / click_to_frame_ms recorded)"

            # M2.5: скриншот после клика обязан отличаться от baseline (SHA256);
            # иначе «after-click» не доказывает, что клик отрисовался.
            $p01 = Join-Path $shots "01-baseline.png"
            $p02 = Join-Path $shots "02-after-click.png"
            $h01 = if (Test-Path $p01) { (Get-FileHash -Path $p01 -Algorithm SHA256).Hash } else { "missing" }
            $h02 = if (Test-Path $p02) { (Get-FileHash -Path $p02 -Algorithm SHA256).Hash } else { "missing" }
            $m25Ok = ($h01 -ne "missing") -and ($h02 -ne "missing") -and ($h01 -ne $h02)
            Record-Check "M2.5" "01-baseline != 02-after-click (SHA256)" "different" ("01=" + $h01 + " 02=" + $h02) $m25Ok
            Out-Log ("M2.5 SHA256: 01-baseline=" + $h01 + " 02-after-click=" + $h02)
            $script:Notes += "M2.5: SHA256 01-baseline=" + $h01 + " 02-after-click=" + $h02

            # --- M3: idle 2.5s -> fps == 0, idle_ms > 2000, frame_ms.count stable ---
            Out-Log "=== M3: waiting 2500ms idle ==="
            Start-Sleep -Milliseconds 2500
            $mi = Get-Metrics
            if ($mi) {
                $fpsI = [double]$mi.fps
                $idleI = [double]$mi.idle_ms
                Check "M3.1" "fps == 0" 0 $fpsI
                Check-Gt "M3.2" "idle_ms > 2000" 2000 $idleI
                # frame_ms.count не должен меняться между двумя state через 1 с
                # (read-only команды не вызывают redraw — T3b).
                $frame1 = Get-Count $mi.frame_ms
                Start-Sleep -Milliseconds 1000
                $mi2 = Get-Metrics
                $frame2 = if ($mi2) { Get-Count $mi2.frame_ms } else { 0 }
                Check "M3.3" "frame_ms.count stable (1s apart)" $frame1 $frame2
                $script:Notes += "M3: fps=" + $fpsI + ", idle_ms=" + $idleI + ", frame_ms.count " + $frame1 + " -> " + $frame2
            } else {
                Check "M3.1" "fps == 0" 0 $null
                Check-Gt "M3.2" "idle_ms > 2000" 2000 $null
                Check "M3.3" "frame_ms.count stable (1s apart)" 0 0
            }
            # screenshot at idle (after the metrics check; SHOT triggers a redraw but the check is done)
            Shot "03-idle" "idle state (fps=0, idle_ms>2000)"

            # --- M4: Web UI HTML + /api/state JSON with metrics ---
            if ($script:WebPort) {
                $html = Get-WebWithRetry ("http://127.0.0.1:" + $script:WebPort + "/")
                $ids = @("metrics","metrics-meta","metric-fps","metric-frame","metric-diff","metric-layout","metric-click","metric-click-to-frame","metric-idle")
                if ($html) {
                    $missing = @()
                    foreach ($id in $ids) {
                        if (-not ($html.Contains('id="' + $id + '"'))) { $missing += $id }
                    }
                    if ($missing.Count -eq 0) { $m41Detail = "all present"; $m41Ok = $true }
                    else { $m41Detail = "missing: " + ($missing -join ", "); $m41Ok = $false }
                    Record-Check "M4.1" "html has all metrics ids" "all present" $m41Detail $m41Ok
                    $statePos = $html.IndexOf('id="state"')
                    $metricsPos = $html.IndexOf('id="metrics"')
                    $logPos = $html.IndexOf('id="log"')
                    $ok = ($statePos -ge 0) -and ($metricsPos -gt $statePos) -and ($logPos -gt $metricsPos)
                    Record-Check "M4.2" "metrics panel between state and event log" "state<metrics<log" ("state=" + $statePos + " metrics=" + $metricsPos + " log=" + $logPos) $ok
                } else {
                    Record-Check "M4.1" "html has all metrics ids" "all present" "no html" $false
                    Record-Check "M4.2" "metrics panel between state and event log" "state<metrics<log" "no html" $false
                }
                $stateJson = Get-WebWithRetry ("http://127.0.0.1:" + $script:WebPort + "/api/state")
                if ($stateJson) {
                    try {
                        $so = ConvertFrom-Json $stateJson
                        Check "M4.3" "/api/state ok" $true $so.ok
                        $mWeb = $so.result.metrics
                        Record-Check "M4.4" "/api/state result.metrics present" $true ($null -ne $mWeb) ($null -ne $mWeb)
                        if ($mWeb) {
                            Check-Ge "M4.5" "/api/state metrics.count >= 1" 1 $mWeb.count
                        } else {
                            Check-Ge "M4.5" "/api/state metrics.count >= 1" 1 0
                        }
                    } catch {
                        Record-Check "M4.3" "/api/state ok" $true $false
                        Record-Check "M4.4" "/api/state result.metrics present" $true $false
                        Check-Ge "M4.5" "/api/state metrics.count >= 1" 1 0
                    }
                } else {
                    Record-Check "M4.3" "/api/state ok" $true $false
                    Record-Check "M4.4" "/api/state result.metrics present" $true $false
                    Check-Ge "M4.5" "/api/state metrics.count >= 1" 1 0
                }
                # M4.6: /api/tree в простое по-прежнему отдаёт непустое дерево
                # (SSE жив; read-only команды работают без redraw).
                $treeJson = Get-WebWithRetry ("http://127.0.0.1:" + $script:WebPort + "/api/tree")
                if ($treeJson) {
                    try {
                        $to = ConvertFrom-Json $treeJson
                        $treeResult = $to.result
                        $treeNonEmpty = ($null -ne $treeResult) -and ($null -ne $treeResult.key)
                        $m46Ok = ([bool]$to.ok) -and $treeNonEmpty
                        $treeDetail = "ok=" + $to.ok + ", result.key=" + $treeResult.key
                        Record-Check "M4.6" "/api/tree returns non-empty tree" $true $treeDetail $m46Ok
                    } catch {
                        Record-Check "M4.6" "/api/tree returns non-empty tree" $true "parse error" $false
                    }
                } else {
                    Record-Check "M4.6" "/api/tree returns non-empty tree" $true "no response" $false
                }
            } else {
                $script:Notes += "M4: web UI not started (web_port=null) — skipped"
                Record-Check "M4.1" "html has all metrics ids" "all present" "web UI not started" $false
                Record-Check "M4.2" "metrics panel between state and event log" "state<metrics<log" "web UI not started" $false
                Record-Check "M4.3" "/api/state ok" $true $false
                Record-Check "M4.4" "/api/state result.metrics present" $true $false
                Check-Ge "M4.5" "/api/state metrics.count >= 1" 1 0
                Record-Check "M4.6" "/api/tree returns non-empty tree" $true "web UI not started" $false
            }

            # --- M5: regression PING/TREE/LAYOUT/state ---
            # PING — по сырому TCP (CLI-подкоманды `ping` нет); сервер отвечает PONG.
            $ping = Invoke-Devtools-Tcp "PING" $script:LightPort "ping"
            Check "M5.1" "PING -> PONG" "PONG" (Join-Output $ping)
            $tree = Get-Tree
            $row0001 = Get-ByKey $tree "tbl:users:row-r0001"
            Check "M5.2" "TREE contains row r0001" $true ($null -ne $row0001)
            $rawLayout = Invoke-Dt "layout" @() "layout"
            $layout = $null
            if ($rawLayout) { try { $layout = ConvertFrom-Json (Join-Output $rawLayout) } catch { } }
            $layoutNode = $null
            if ($layout) { $layoutNode = Get-ByKey $layout "tbl:users:row-r0001" }
            $layoutOk = $false
            $layoutDetail = ""
            if ($null -ne $layoutNode -and $null -ne $layoutNode.x) {
                $layoutOk = $true
                $layoutDetail = "x=" + $layoutNode.x + " y=" + $layoutNode.y + " w=" + $layoutNode.w + " h=" + $layoutNode.h
            } else {
                $layoutDetail = "no node in layout"
            }
            Record-Check "M5.3" "LAYOUT has row r0001 with x/y/w/h" $true $layoutDetail $layoutOk
            $snap = Get-Snapshot
            $snapOk = $false
            $snapDetail = ""
            if ($snap) {
                $hasFields = ($null -ne $snap.window_token) -and ($null -ne $snap.vdom) -and ($null -ne $snap.state)
                # 0.25.0 S2.2: SnapshotBuilder передаёт раскладку в снимок
                # (раньше layout всегда был null); в готовом приложении layout
                # присутствует в SNAPSHOT.
                $layoutPresent = ($null -ne $snap.layout)
                $snapOk = $hasFields -and $layoutPresent
                $layoutDetail = if ($layoutPresent) { "present" } else { "null" }
                $snapDetail = "window_token=" + $snap.window_token + " vdom=" + ([bool]$snap.vdom) + " state=" + ([bool]$snap.state) + " layout=" + $layoutDetail
            } else {
                $snapDetail = "no snapshot"
            }
            Record-Check "M5.4" "state has window_token/vdom/state, layout present (0.25.0 S2.2)" $true $snapDetail $snapOk
            Check "M5.5" "state.filtered = 10000" 10000 ($snap.state.filtered)

            # --- M6: unchanged state/tree CLI flags (additive metrics) ---
            $snap6 = Get-Snapshot
            $snap6Ok = $false
            $snap6Detail = ""
            if ($snap6) {
                $snap6Ok = ($null -ne $snap6.window_token) -and ($null -ne $snap6.vdom) -and ($null -ne $snap6.state)
                $snap6Detail = "window_token=" + $snap6.window_token + " vdom=" + ([bool]$snap6.vdom) + " state=" + ([bool]$snap6.state) + " layout=null"
            } else {
                $snap6Detail = "no snapshot"
            }
            Record-Check "M6.1" "state --json --port returns original fields" $true $snap6Detail $snap6Ok
            Record-Check "M6.2" "state has additive metrics field" $true ($null -ne $snap6.metrics) ($null -ne $snap6.metrics)
            $tree6 = Get-Tree
            $tree6Ok = $false
            $tree6Detail = ""
            if ($tree6) {
                $tree6Ok = $true
                $tree6Detail = "tree root present"
            } else {
                $tree6Detail = "no tree"
            }
            Record-Check "M6.3" "tree --json --port returns valid tree" $true $tree6Detail $tree6Ok

            if ($script:FailCount -gt 0) { $script:ExitCode = 1 } else { $script:ExitCode = 0 }
        }
    }
} catch {
    $script:ExitCode = 1
    Out-Log ("Ошибка: " + $_)
} finally {
    if ($KeepOpen) {
        Out-Log "=== App left running (KeepOpen) ==="
    } elseif ($script:LaunchedOk) {
        Stop-App
    } elseif ($script:Launched) {
        Out-Log "=== Launch failed; attempting cleanup stop ==="
        try { & $LightBin dev --stop 2>&1 | ForEach-Object { Out-Log $_ } } catch { }
    }
    Pop-Location
}

Write-Summary
exit $script:ExitCode
