<#
  PHASE B (0.23.0): воспроизводимый E2E-раннер по example data-table.

  Запускает examples/data-table фоново (`light dev --agent --detach`)
  из её каталога и проверяет через `light devtools`:
  - виртуализацию таблицы (10000 строк, скролл до конца -> r10000);
  - фильтрацию через `<text v-model="query">` + `watch` + `set_rows`;
  - пагинацию (`pages`) и бесконечную подгрузку (`<list>`);
  - клик по строке и события `@scroll`.

  Пишет verify/0.23.0-B/e2e/summary.md и завершается exit 1 при любом FAIL.

  Запуск:
      pwsh -NoProfile -File scripts/e2e-data-table.ps1
      pwsh -NoProfile -File scripts/e2e-data-table.ps1 -KeepOpen
      pwsh -NoProfile -File scripts/e2e-data-table.ps1 -LightBin C:\path\to\light.exe

  ВАЖНО (запуск): `light dev --detach` пересоздаёт себя в фоне; дочерний
  процесс наследует write-end пайпа stdout родителя (Windows), поэтому захват
  stdout через `& cmd 2>&1` вешается до остановки приложения. Запуск делаем
  через Start-Process с перенаправлением stdout/stderr в файлы и опрашиваем
  файл на первую JSON-строку (начинается с `{`).
#>

[CmdletBinding()]
param(
    [string]$LightBin,
    [string]$OutDir,
    # 300 с: смена minor-версии инвалидирует `target/hot-build`, и холодная
    # сборка data-table (winit и т. д.) может занять больше минуты.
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
$defaultOut = Join-Path $root "verify\0.23.0-B\e2e"
$out = if ($OutDir) { $OutDir } else { $defaultOut }
$out = [System.IO.Path]::GetFullPath($out)
New-Item -ItemType Directory -Force -Path $out | Out-Null
$logs = Join-Path $out "logs"
New-Item -ItemType Directory -Force -Path $logs | Out-Null
$launchOut = Join-Path $out "launch.out"
$launchErr = Join-Path $out "launch.err"
$summaryPath = Join-Path $out "summary.md"

# D4: чистка старых артефактов — они не должны выглядеть как доказательство
# нового прогона, а logs/ не должен расти до сотен файлов.
Get-ChildItem -Path $out -Filter *.png -ErrorAction SilentlyContinue | Remove-Item -Force
Get-ChildItem -Path $logs -ErrorAction SilentlyContinue | Remove-Item -Force
if (Test-Path $launchOut) { Remove-Item $launchOut -Force }
if (Test-Path $launchErr) { Remove-Item $launchErr -Force }
if (Test-Path $summaryPath) { Remove-Item $summaryPath -Force }

# --- Глобальное состояние ---
$script:FailCount = 0
$script:PassCount = 0
$script:Checks = @()
$script:LogCount = 0
# Порог: PASS только если прогонён минимум N проверок (защита от «PASS (0/0)»).
$script:MinChecks = 30
$script:Notes = @(
    "Ограничение 0.22.0: скролл-события доставляются скроллерам и предкам; `@scroll` размещён на обёртке над <table>."
)
$script:Screenshots = @()
$script:LightPort = $null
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

function Out-Log {
    param([string]$Msg)
    Write-Host $Msg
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

# Click-Many: отправляет N команд `CLICK <key>` по одному TCP-соединению к
# DevTools (сервер обрабатывает команды последовательно, одна строка-ответ
# на команду: ok:true / ok:false / timeout). Вместо N запусков
# `light devtools click` — быстрее и не засоряет logs/ файлами.
# Возвращает количество полученных ответов.
function Click-Many {
    param([string]$Key, [int]$Times)
    $client = [System.Net.Sockets.TcpClient]::new()
    $client.Connect("127.0.0.1", $script:LightPort)
    $stream = $client.GetStream()
    $writer = [System.IO.StreamWriter]::new($stream)
    $reader = [System.IO.StreamReader]::new($stream)
    $responses = 0
    for ($i = 0; $i -lt $Times; $i++) {
        $writer.WriteLine("CLICK " + $Key)
        $writer.Flush()
        $resp = $reader.ReadLine()
        if ($null -eq $resp) {
            throw "devtools: соединение закрыто на клике #$i"
        }
        $responses++
    }
    $writer.Dispose()
    $client.Dispose()
    return $responses
}

# Get-State: возвращает объект .state (корень снимка содержит
# window_token/vdom/state/layout — не .state). Маркер — поле `filtered`,
# которое есть только в этом приложении.
function Get-State {
    $raw = Invoke-Dt "state" @() "state"
    if ($raw -match '"filtered"') {
        try {
            return (ConvertFrom-Json $raw).state
        } catch {
            return $null
        }
    }
    return $null
}

# Find-Key: находит узел по aria-label и возвращает .key.
function Find-Key {
    param([string]$Label)
    $raw = Invoke-Dt "find" @("--attr", "aria-label=$Label") "find-$Label"
    $raw = Join-Output $raw
    if ($raw) {
        try {
            $f = ConvertFrom-Json $raw
            if ($f.key) { return $f.key }
        } catch { }
    }
    throw ("узел aria-label=" + $Label + " не найден в runtime-дереве (проверь, что шаблон не откатился на static)")
}

# Get-Key: обёртка над Find-Key — возвращает $null и печатает сообщение.
function Get-Key {
    param([string]$Label)
    try {
        return (Find-Key $Label)
    } catch {
        Out-Log ("WARNING: " + $_.Exception.Message)
        return $null
    }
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

function Check-NotEquals {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = -not ([string]$Actual -eq [string]$Expected)
    Record-Check $Step $Name $Expected $Actual $ok
}

function Check-Ge {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = ([long]$Actual) -ge ([long]$Expected)
    Record-Check $Step $Name $Expected $Actual $ok
}

# Get-Tree: возвращает корень дерева (JSON) из команды `tree`.
function Get-Tree {
    $raw = Invoke-Dt "tree" @() "tree"
    try {
        return (ConvertFrom-Json $raw)
    } catch {
        return $null
    }
}

# Get-TextValues: все непустые значения `text` в дереве (документный порядок).
function Get-TextValues {
    param([object]$Node)
    $res = @()
    if ($null -eq $Node) { return $res }
    if ($null -ne $Node.text -and $Node.text -ne "") { $res += [string]$Node.text }
    if ($Node.children) {
        foreach ($child in $Node.children) { $res += Get-TextValues $child }
    }
    return $res
}

# Get-FirstKey: первый узел в документном порядке, ключ которого совпадает с
# регулярным выражением `Pattern`.
function Get-FirstKey {
    param([object]$Node, [regex]$Pattern)
    if ($null -eq $Node) { return $null }
    if ($Node.key -and $Pattern.IsMatch($Node.key)) { return $Node.key }
    if ($Node.children) {
        foreach ($child in $Node.children) {
            $r = Get-FirstKey $child $Pattern
            if ($r) { return $r }
        }
    }
    return $null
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

# Is-InSubtree: есть ли в поддереве узла с ключом ParentKey узел с ключом
# ChildKey (включая сам ParentKey).
function Is-InSubtree {
    param([object]$Tree, [string]$ParentKey, [string]$ChildKey)
    $parent = Get-ByKey $Tree $ParentKey
    if ($null -eq $parent) { return $false }
    return ($null -ne (Get-ByKey $parent $ChildKey))
}

# Shot: делает скриншот в $out/<Name>.png и проверяет размер > 10 КБ.
function Shot {
    param([string]$Name, [string]$Description = "")
    $path = Join-Path $out "$Name.png"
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

# Write-Summary: пишет verify/0.23.0-B/e2e/summary.md.
function Write-Summary {
    $summaryPath = Join-Path $out "summary.md"
    $lines = @()
    $lines += "# E2E data-table (0.23.0) — " + [System.DateTime]::UtcNow.ToString("yyyy-MM-dd HH:mm:ss")
    $lines += ""
    $lines += "- Команда: ``pwsh -NoProfile -File scripts/e2e-data-table.ps1``"
    $lines += "- Light: ``" + $LightBin + "`` (LastWriteTime: " + $lightLastWrite + "), порт: " + $script:LightPort + ", PID: " + $script:LightPid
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
            $lines += ("- [" + $s.Name + "](" + $s.Name + ".png) — " + $s.Description)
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
    Out-Log "=== Launch: light dev --agent --detach --no-web --no-auto-install ==="
    Start-Process -FilePath $LightBin -ArgumentList "dev", "--agent", "--detach", "--no-web", "--no-auto-install" `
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
            $s = Get-State
            if ($s) { $ready = $true; break }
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

            # --- 0.1. state defaults ---
            $s = Get-State
            Check "0.1" "filtered=10000" 10000 $s.filtered
            Check "0.1" "list_loaded=50" 50 $s.list_loaded
            Check "0.1" "clicks=0" 0 $s.clicks
            Check "0.1" "page=0" 0 $s.page
            Check "0.1" "scroll_events=0" 0 $s.scroll_events
            Check "0.1" "query empty" "" $s.query
            Check "0.1" "selected empty" "" $s.selected

            # --- 0.2. baseline shot ---
            Shot "01-baseline" "initial state (before any action)"

            # --- 0.3. find query field key (runtime, not static) ---
            $qkey = Get-Key "field-query"
            Check "0.3" "field-query key non-empty" $true ($qkey -ne $null -and $qkey -ne "")

            # --- 1. filter "city-07" -> filtered=500, first row r0006 ---
            if ($qkey) {
                $raw = Invoke-Dt "type" @("--key", $qkey, "city-07") "type-city-07"
                Start-Sleep -Milliseconds 500
                $s = Get-State
                Check "1.1" "filtered=500" 500 $s.filtered
                $tree = Get-Tree
                $first = Get-FirstKey $tree ([regex]'^tbl:users:row-r\d{4}$')
                Check "1.2" "first row=r0006" "tbl:users:row-r0006" $first
            } else {
                Record-Check "1.1" "filtered=500" 500 $null $false
                Record-Check "1.2" "first row=r0006" "tbl:users:row-r0006" $null $false
            }

            # --- 2. filter "zzz" -> filtered=0 + "Нет данных" ---
            if ($qkey) {
                $raw = Invoke-Dt "type" @("--key", $qkey, "zzz") "type-zzz"
                Start-Sleep -Milliseconds 500
                $s = Get-State
                Check "2.1" "filtered=0" 0 $s.filtered
                $tree = Get-Tree
                $texts = Get-TextValues $tree
                Check "2.2" "empty state 'Нет данных'" $true ($texts -contains "Нет данных")
                Shot "02-empty" "empty state (no rows match filter)"
            } else {
                Record-Check "2.1" "filtered=0" 0 $null $false
                Record-Check "2.2" "empty state 'Нет данных'" $true $null $false
            }

            # --- 3. clear -> filtered=10000, first row r0001 ---
            if ($qkey) {
                $raw = Invoke-Dt "type" @("--key", $qkey, "") "type-clear"
                Start-Sleep -Milliseconds 500
                $s = Get-State
                Check "3.1" "filtered=10000" 10000 $s.filtered
                $tree = Get-Tree
                $first = Get-FirstKey $tree ([regex]'^tbl:users:row-r\d{4}$')
                Check "3.2" "first row=r0001" "tbl:users:row-r0001" $first
            } else {
                Record-Check "3.1" "filtered=10000" 10000 $null $false
                Record-Check "3.2" "first row=r0001" "tbl:users:row-r0001" $null $false
            }

            # --- 11. B-UI-4: grid, slots and pagination placement ---
            # Блок исполняется до скролла (check 5), поэтому row-r0001
            # отрисована и лежит наверху скроллера.
            $rawLayout = Invoke-Dt "layout" @() "layout"
            $layout = $null
            if ($rawLayout) { try { $layout = ConvertFrom-Json $rawLayout } catch { } }

            # --- 11.1. grid: header cells and row-r0001 cells align by x and w ---
            $ok = $true
            $detail = ""
            if ($null -eq $layout) {
                $ok = $false
                $detail = "layout not found"
            } else {
                for ($i = 0; $i -lt 4; $i++) {
                    $hc = Get-ByKey $layout "tbl:users:header:c$i"
                    $rc = Get-ByKey $layout "tbl:users:row-r0001:c$i"
                    if ($null -eq $hc -or $null -eq $rc) {
                        $ok = $false
                        $detail = "cell c$i not found in layout"
                        break
                    }
                    $dx = [math]::Abs([double]$hc.x - [double]$rc.x)
                    $dw = [math]::Abs([double]$hc.w - [double]$rc.w)
                    if ($dx -gt 0.5 -or $dw -gt 0.5) {
                        $ok = $false
                        $detail = "c$i" + ": dx=" + $dx + " dw=" + $dw
                        break
                    }
                }
                if ($ok) {
                    $detail = "c0..c3 aligned (dx<=0.5, dw<=0.5)"
                }
            }
            Record-Check "11.1" "grid: header/row-r0001 c0..c3 x+w match (±0.5)" $true $detail $ok

            # --- 11.2. grid: w(c1)/w(c0) == 2.0 (column-spans 2,4,4,2) ---
            $ok = $false
            $detail = ""
            if ($null -ne $layout) {
                $hc0 = Get-ByKey $layout "tbl:users:header:c0"
                $hc1 = Get-ByKey $layout "tbl:users:header:c1"
                if ($null -ne $hc0 -and $null -ne $hc1 -and [double]$hc0.w -gt 0) {
                    $ratio = [double]$hc1.w / [double]$hc0.w
                    $ok = ([math]::Abs($ratio - 2.0)) -le 0.02
                    $detail = "w(c0)=" + $hc0.w + " w(c1)=" + $hc1.w + " ratio=" + $ratio
                } else {
                    $detail = "cells c0/c1 not found"
                }
            } else {
                $detail = "layout not found"
            }
            Record-Check "11.2" "grid: w(c1)/w(c0) == 2.0 (±0.02)" $true $detail $ok

            # --- 11.3. field-query (query input) inside tbl:users:header subtree ---
            $qkey = Get-Key "field-query"
            $ok = $false
            $detail = ""
            if ($qkey) {
                $tree = Get-Tree
                $ok = Is-InSubtree $tree "tbl:users:header" $qkey
                $detail = "key=" + $qkey
            } else {
                $detail = "field-query not found"
            }
            Record-Check "11.3" "field-query in tbl:users:header subtree" $true $detail $ok

            # --- 11.4. footer-note inside tbl:users2:footer subtree ---
            $fnkey = Get-Key "footer-note"
            $ok = $false
            $detail = ""
            if ($fnkey) {
                $tree = Get-Tree
                $ok = Is-InSubtree $tree "tbl:users2:footer" $fnkey
                $detail = "key=" + $fnkey
            } else {
                $detail = "footer-note not found"
            }
            Record-Check "11.4" "footer-note in tbl:users2:footer subtree" $true $detail $ok

            # --- 11.5. tbl:users2:label (pagination) inside tbl:users2:header subtree ---
            $tree = Get-Tree
            $ok = Is-InSubtree $tree "tbl:users2:header" "tbl:users2:label"
            $detail = "pagination=header"
            Record-Check "11.5" "tbl:users2:label in tbl:users2:header subtree" $true $detail $ok

            # --- 11.6. tbl:users:body exists ---
            $body = Get-ByKey $tree "tbl:users:body"
            Check "11.6" "tbl:users:body exists" $true ($null -ne $body)

            # --- 11.7. screenshot: header/footer slots with pagination in header ---
            Shot "06-header-footer-slot" "header slot (query/filtered) + footer slot (footer-note) + pagination in header"

            # --- 4. click row r0003 -> selected=r0003, clicks=1 ---
            $raw = Invoke-Dt "click" @("--key", "tbl:users:row-r0003") "click-row-r0003"
            Start-Sleep -Milliseconds 300
            $s = Get-State
            Check "4.1" "selected=r0003" "r0003" $s.selected
            Check "4.2" "clicks=1" 1 $s.clicks

            # --- 5. wheel virtual table to bottom -> r10000 visible ---
            $raw = Invoke-Dt "wheel" @("--key", "tbl:users:scroller", "--dy", "1000000") "wheel-users-bottom"
            Start-Sleep -Milliseconds 500
            $tree = Get-Tree
            $texts = Get-TextValues $tree
            $hasR10000 = ($texts -contains "r10000") -or ($null -ne (Get-ByKey $tree "tbl:users:row-r10000"))
            Check "5.1" "row r10000 visible" $true $hasR10000
            Shot "03-bottom" "virtual table scrolled to bottom (r10000 visible)"

            # --- 6. wheel list to bottom -> list_loaded=100 ---
            $raw = Invoke-Dt "wheel" @("--key", "lst:feed:scroller", "--dy", "1000000") "wheel-feed-bottom"
            Start-Sleep -Milliseconds 500
            $s = Get-State
            Check "6.1" "list_loaded=100" 100 $s.list_loaded

            # --- 7. click users2 next -> page=1, "Стр. 2 из 500" ---
            $raw = Invoke-Dt "click" @("--key", "tbl:users2:next") "click-users2-next"
            Start-Sleep -Milliseconds 500
            $s = Get-State
            Check "7.1" "page=1" 1 $s.page
            $tree = Get-Tree
            $label = Get-ByKey $tree "tbl:users2:label"
            Check "7.2" "footer 'Стр. 2 из 500'" "Стр. 2 из 500" $label.text
            $texts = Get-TextValues $tree
            Check "7.3" "users2 contains row-r0021" $true ($texts -contains "r0021")
            # PS 5.1: `-not (...)` как positional-аргумент парсится как $null —
            # вычисляем в переменную и оборачиваем в скобки.
            $hasR0001 = $texts -contains "r0001"
            Check "7.4" "users2 does not contain row-r0001" $true (-not $hasR0001)

            # --- 7.5. page 2: row r0021 is inside the scroller viewport ---
            # Rectangles are taken dynamically from `tbl:users2:scroller-p-1`
            # (the header height depends on the position of the pagination).
            $rawLayout = Invoke-Dt "layout" @() "layout"
            $layout = $null
            if ($rawLayout) { try { $layout = ConvertFrom-Json $rawLayout } catch { } }
            $row = Get-ByKey $layout "tbl:users2:row-r0021"
            $scroller = Get-ByKey $layout "tbl:users2:scroller-p-1"
            if ($null -ne $row -and $null -ne $scroller) {
                $ok = ($row.y -ge $scroller.y) -and (([double]$row.y + 32) -le ($scroller.y + $scroller.h))
                $detail = "row y=" + $row.y + " scroller y=" + $scroller.y + " h=" + $scroller.h
            } else {
                $ok = $false
                $detail = "row=" + ([string]$row) + " scroller=" + ([string]$scroller)
            }
            Record-Check "7.5" "row r0021 in scroller-p-1 viewport" $true $detail $ok

            # --- 7.6. scroller key carries the page number ---
            $scrollerKey = Get-ByKey $tree "tbl:users2:scroller-p-1"
            Check "7.6" "scroller key tbl:users2:scroller-p-1 in tree" $true ($null -ne $scrollerKey)

            # --- 7.7. screenshot of page 2 (rows visible) ---
            Shot "04-pages-2" "pages mode, page 2 (r0021..r0040 visible in scroller)"

            # --- 7.8. prev -> r0001 visible; next x499 -> last page ---
            $raw = Invoke-Dt "click" @("--key", "tbl:users2:prev") "click-users2-prev"
            Start-Sleep -Milliseconds 500
            $tree = Get-Tree
            $texts = Get-TextValues $tree
            $r0001Visible = $texts -contains "r0001"
            $clicked = Click-Many "tbl:users2:next" 499
            Start-Sleep -Milliseconds 500
            $tree = Get-Tree
            $label = Get-ByKey $tree "tbl:users2:label"
            $footer = $label.text
            $ok = $r0001Visible -and ($footer -eq "Стр. 500 из 500")
            Record-Check "7.8" "prev: r0001 visible; next x499: 'Стр. 500 из 500'" $true ("r0001=" + $r0001Visible + "; clicks=" + $clicked + "; footer='" + $footer + "'") $ok

            # --- 10.1. filter while scrolled to bottom: offset clamps to new content ---
            # Таблица users (virtual) отрисована в 10000 строк и прокручена вниз
            # (check 5, offset=319700). Фильтр city-07 уменьшает до 500 строк;
            # смещение прокрутки (319700) должно клампиться до нового
            # max_scroll (500*32-300=15700), чтобы последние строки оставались
            # видимыми, а не уходили за конец списка.
            $qkey = Get-Key "field-query"
            $ok = $false
            $detail = ""
            if ($qkey) {
                $raw = Invoke-Dt "type" @("--key", $qkey, "city-07") "type-city-07-2"
                Start-Sleep -Milliseconds 500
                $s = Get-State
                $filtered = $s.filtered
                $tree = Get-Tree
                $r9986 = ($null -ne (Get-ByKey $tree "tbl:users:row-r9986"))
                # Отрицательная проверка: первая строка (r0006) не отрисована —
                # доказывает, что смещение клампилось в низ, а не сбросилось в 0.
                $r0006 = ($null -ne (Get-ByKey $tree "tbl:users:row-r0006"))
                $rawLayout = Invoke-Dt "layout" @() "layout"
                $layout = $null
                if ($rawLayout) { try { $layout = ConvertFrom-Json $rawLayout } catch { } }
                $scroller = Get-ByKey $layout "tbl:users:scroller"
                $row9986 = Get-ByKey $layout "tbl:users:row-r9986"
                $rowInScroller = $false
                if ($null -ne $scroller -and $null -ne $row9986) {
                    $rowInScroller = ($row9986.y -ge $scroller.y) -and (([double]$row9986.y + 32) -le ($scroller.y + $scroller.h))
                }
                $detail = "filtered=" + $filtered + "; r9986=" + $r9986 + "; r0006_in_tree=" + $r0006 + "; r9986_in_scroller=" + $rowInScroller
                $ok = ($filtered -eq 500) -and $r9986 -and (-not $r0006) -and $rowInScroller
            } else {
                $detail = "field-query key not found"
            }
            Record-Check "10.1" "filter while scrolled: filtered=500, r9986 in scroller, r0006 not in tree" $true $detail $ok

            # --- 10.2. screenshot after filter while scrolled ---
            Shot "05-filter-after-scroll" "virtual table after city-07 filter while scrolled to bottom (last rows visible)"

            # --- 8. scroll events (from @scroll on virtual table wrapper) ---
            $s = Get-State
            Check-Ge "8.1" "scroll_events>=1" 1 $s.scroll_events

            # --- 9. diagnostics ---
            $logContent = ""
            if ($script:LightLog -and (Test-Path $script:LightLog)) {
                $logContent = Read-Log-File $script:LightLog
            }
            $bad1 = ([regex]::Matches($logContent, "runtime-шаблон не разобрался")).Count
            $bad2 = ([regex]::Matches($logContent, "runtime parse failed")).Count
            Check "9.1" "no 'runtime-шаблон не разобрался'" 0 $bad1
            Check "9.1" "no 'runtime parse failed'" 0 $bad2
            if ($logContent -match "runtime-templates enabled") {
                Check "9.2" "runtime-templates enabled" $true $true
            } else {
                Record-Check "9.2" "runtime-templates enabled" $true $false
            }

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
