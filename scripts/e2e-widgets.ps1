<#
  PHASE5-04: воспроизводимый E2E-раннер по виджет-галерее (0.22.0).

  Запускает examples/widgets-gallery фоново (`light dev --agent --detach`)
  из её каталога и прогоняет все элементы/события/формы/CSS/иконки/виджеты
  через `light devtools`, проверяя изменение `state` после каждого действия
  (не `ok:true` — это лишь «событие доставлено в окно», а действительно —
  изменилось поле состояния). Делает скриншоты «до/после», пишет
  verify/phase5-04/summary.md и завершается exit 1 при любом FAIL.

  Запуск:
      pwsh -NoProfile -File scripts/e2e-widgets.ps1
      pwsh -NoProfile -File scripts/e2e-widgets.ps1 -KeepOpen
      pwsh -NoProfile -File scripts/e2e-widgets.ps1 -LightBin C:\path\to\light.exe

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
    # сборка widgets-gallery (winit и т. д.) может занять больше минуты.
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

$gallery = Join-Path $root "examples\widgets-gallery"
if (-not (Test-Path $gallery)) {
    Write-Host "Ошибка: каталог галереи не найден: $gallery"
    exit 2
}
$lightLastWrite = (Get-Item $LightBin).LastWriteTime

# Абсолютный каталог артефактов — вычисляем ДО Push-Location.
$defaultOut = Join-Path $root "verify\phase5-04"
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
$script:Notes = @(
    "Ограничение 0.22.0: select не меняется через DevTools; поле city остаётся 'msk'.",
    "Ограничение: !important и color не проверяются автоматически через DevTools (нет команды «стиль узла»); проверено визуально по baseline-скриншоту (01-baseline)."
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
# Процесс light dev удерживает лог открытым на время всего запуска, поэтому
# обычный ReadAllText падает с «being used by another process»; общий read/write
# доступ позволяет читать файл, пока приложение работает. Ретраи на случай временных сбоев.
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

# Get-State: возвращает объект .state (корень снимка содержит
# window_token/vdom/state/layout — не .state).
function Get-State {
    $raw = Invoke-Dt "state" @() "state"
    if ($raw -match '"last_event"') {
        try {
            return (ConvertFrom-Json $raw).state
        } catch {
            return $null
        }
    }
    return $null
}

# Find-Key: находит узел по aria-label и возвращает .key.
# Падает с понятным сообщением, если узел не найден (возможный откат на static).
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

# Get-Key: обёртка над Find-Key — возвращает $null и печатает сообщение,
# если узел не найден (чтобы раннер смог продолжить остальные проверки).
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

function Check-StartsWith {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = ([string]$Actual -like "$([string]$Expected)*")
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

function Check-Gt {
    param([string]$Step, [string]$Name, [object]$Expected, [object]$Actual)
    $ok = ([double]$Actual) -gt ([double]$Expected)
    Record-Check $Step $Name $Expected $Actual $ok
}

function Check-Within {
    param([string]$Step, [string]$Name, [double]$Expected, [object]$Actual, [double]$Tol = 1.0)
    $ok = ([double]$Actual -ge ($Expected - $Tol)) -and ([double]$Actual -le ($Expected + $Tol))
    Record-Check $Step $Name $Expected $Actual $ok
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

# Get-AllByKey: возвращает ВСЕ узлы с заданным ключом (иконки имеют общий ключ "icon").
function Get-AllByKey {
    param([object]$Node, [string]$Key)
    $res = @()
    if ($null -eq $Node) { return $res }
    if ($Node.key -and $Node.key -eq $Key) { $res += $Node }
    if ($Node.children) {
        foreach ($child in $Node.children) { $res += Get-AllByKey $child $Key }
    }
    return $res
}

# Get-TextNodes: возвращает все узлы с непустым text.
function Get-TextNodes {
    param([object]$Node)
    $res = @()
    if ($null -eq $Node) { return $res }
    if ($null -ne $Node.text -and $Node.text -ne "") { $res += $Node }
    if ($Node.children) {
        foreach ($child in $Node.children) { $res += Get-TextNodes $child }
    }
    return $res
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
# Возвращает объект { Port, Pid } или $null. Форматы pid из instance.rs:
# «(pid Some(<n>))», «(pid <n>)», «(pid None)».
# Лог-файл накапливается между прогонами, поэтому берём ПОСЛЕДНИЙ совпадений —
# это текущий прогон (строки ранние прогонов выше по логу).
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

# Stop-Failed-Launch: после неудачного запуска останавливает супервизор
# (best effort), ждёт до 5 с, при необходимости убивает принудительно,
# затем проверяет порт. Строка «0.0 port free» = PASS, если процесс Light
# не держит порт (занятость чужим процессом — не наш, пользователь останавливает вручную).
function Stop-Failed-Launch {
    param([int]$SupPid = 0, [int]$Port = 9229)
    Out-Log ("=== Launch failed; stopping supervisor (pid=" + $SupPid + ") ===")
    try { & $LightBin dev --stop 2>&1 | ForEach-Object { Out-Log $_ } } catch { }
    # Дождаться до 5 с, пока процесс завершится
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
    # Проверка: порт свободен или занят не-Light процессом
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
    # fallback: если сессия осталась (best effort, ошибку глотаем)
    try {
        & $LightBin devtools session stop 2>&1 | ForEach-Object { Out-Log $_ }
    } catch { }
    # страховка от зависшего окна
    Stop-Process -Id $script:LightPid -Force -ErrorAction SilentlyContinue
    # Проверка: процесс завершён
    if (Get-Process -Id $script:LightPid -ErrorAction SilentlyContinue) {
        Out-Log ("CHECK [FAIL] 17.4 process stopped (pid=" + $script:LightPid + " still running)")
        $script:FailCount++
        $script:Checks += [pscustomobject]@{ Step = "17.4"; Name = "process stopped"; Expected = "stopped"; Actual = "running"; Status = "FAIL" }
    } else {
        Out-Log ("CHECK [PASS] 17.4 process stopped (pid=" + $script:LightPid + ")")
        $script:PassCount++
        $script:Checks += [pscustomobject]@{ Step = "17.4"; Name = "process stopped"; Expected = "stopped"; Actual = "stopped"; Status = "PASS" }
    }
    # Проверка: порт свободен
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

# Write-Summary: пишет verify/phase5-04/summary.md.
function Write-Summary {
    $summaryPath = Join-Path $out "summary.md"
    $lines = @()
    $lines += "# E2E widgets-gallery — " + [System.DateTime]::UtcNow.ToString("yyyy-MM-dd HH:mm:ss")
    $lines += ""
    $lines += "- Команда: ``pwsh -NoProfile -File scripts/e2e-widgets.ps1``"
    $lines += "- Light: ``" + $LightBin + "`` (LastWriteTime: " + $lightLastWrite + "), порт: " + $script:LightPort + ", PID: " + $script:LightPid
    $launchStatus = if ($script:LaunchedOk) { "ok" } else { "failed" }
    if ($script:LaunchReason) {
        $lines += "- launch: " + $launchStatus + " (причина: " + $script:LaunchReason + ")"
    } else {
        $lines += "- launch: " + $launchStatus
    }
    # D1: PASS только если приложение запустилось, нет FAIL и проверок достатково.
    # «PASS (0/0)» запрещена — если проверок нет или запуск не удался, итог «НЕ ПРОВЕРЕНО».
    $total = $script:PassCount + $script:FailCount
    if ($script:FailCount -gt 0) {
        $lines += "- Итог: **FAIL** (" + $script:FailCount + "/" + $total + ")"
    } elseif ($script:LaunchedOk -and $script:PassCount -ge 70) {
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
    # При сбое запуска — последние 20 строк вывода
    if ($script:LaunchTail.Count -gt 0) {
        $lines += ""
        $lines += "## Вывод запуска (последние 20 строк, при сбое запуска)"
        foreach ($l in $script:LaunchTail) { $lines += "- " + $l }
    }
    [System.IO.File]::WriteAllText($summaryPath, ($lines -join "`n") + "`n", [System.Text.Encoding]::UTF8)
    Out-Log ("Summary written to: " + $summaryPath)
}

# --- Главный поток ---
Push-Location $gallery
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
    # Флаги — с `--` (clap long options): без префикса clap примет их как
    # positional-аргументы → extra_cargo_args → `cargo build` упадёт.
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
            # Путь к логу из JSON может быть относительным (CWD-относительным).
            # .NET-текущий каталог ≠ PowerShell CWD (Set-Location не меняет
            # [Environment]::CurrentDirectory), поэтому резолвим через CWD PowerShell.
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
            # D2: сканируем stdout И stderr на «порт занят» (сообщение идёт в stderr).
            $allText = ""
            if (Test-Path $launchOut) { $allText += (Get-Content $launchOut -Encoding UTF8 -Raw) + "`n" }
            if (Test-Path $launchErr) { $allText += (Get-Content $launchErr -Encoding UTF8 -Raw) }
            $busy = Find-PortBusy $allText
            if ($busy) {
                Out-Log ("PORT BUSY: порт занят процессом " + $busy.Pid)
                $script:LaunchReason = ("порт занят процессом " + $busy.Pid)
                Record-Check "0.0" "port busy" "free" ("порт занят процессом " + $busy.Pid) $false
                $script:ExitCode = 1
                # D3: остановка супервизора + проверка порта.
                if ($j.pid) { Stop-Failed-Launch ([int]$j.pid) $busy.Port } else { Stop-Failed-Launch 0 $busy.Port }
            } else {
                $lastLine = $tail | Where-Object { $_ } | Select-Object -Last 1
                if (-not $lastLine) { $lastLine = "(no output)" }
                $script:LaunchReason = "launch failed: " + $lastLine
                Record-Check "0.0" "launch failed" "ok" $lastLine $false
                $script:ExitCode = 1
                # D3: остановка супервизора + проверка порта.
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
        # Порт занят чужим процессом: light dev завершается с ошибкой без JSON.
        # (Формат из instance.rs: "(pid {:?})" где pid: Option<u32> → "(pid Some(<pid>))" или "(pid None)".
        #  Именованные группы (?P<...>) не поддерживаются в .NET-regex этой среды — только capture-группы.)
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
            Check "0.1" "event_count=0" 0 $s.event_count
            Check "0.1" "last_event empty" "" $s.last_event
            Check "0.1" "submitted=0" 0 $s.submitted
            Check "0.1" "typed empty" "" $s.typed
            Check "0.1" "agree=false" $false $s.agree
            Check "0.1" "flagged=false" $false $s.flagged
            Check "0.1" "plain=false" $false $s.plain
            Check "0.1" "plan=free" "free" $s.plan
            Check "0.1" "city=msk" "msk" $s.city
            Check "0.1" "dialog_open=false" $false $s.dialog_open
            Check "0.1" "show_tooltip=false" $false $s.show_tooltip

            # --- 0.2. baseline shot ---
            Shot "01-baseline" "initial state (before any action)"

            # --- 0.3-0.7. find keys (runtime, not static) ---
            Check "0.3" "ev-dblclick key" "on_dblclick" (Get-Key "ev-dblclick")
            Check "0.4" "ev-explicit key" "explicit-key" (Get-Key "ev-explicit")
            Check "0.5" "ev-click key" "on_click" (Get-Key "ev-click")
            Check "0.6" "ev-hover key" "on_mouseenter" (Get-Key "ev-hover")
            Check "0.7" "ev-key key" "on_keydown" (Get-Key "ev-key")

            # --- 1. click ---
            $before = [int](Get-State).event_count
            $raw = Invoke-Dt "click" @("--key", "on_click") "click"
            $s = Get-State
            Check "1" "last_event" "click" $s.last_event
            Check "1" "event_count" ($before + 1) $s.event_count

            # --- 2. dblclick ---
            $raw = Invoke-Dt "dblclick" @("--key", "on_dblclick") "dblclick"
            $s = Get-State
            Check "2" "last_event" "dblclick" $s.last_event

            # --- 3. mouse-down ---
            $raw = Invoke-Dt "mouse-down" @("--key", "on_mousedown", "--button", "right") "mousedown"
            $s = Get-State
            Check "3" "last_event" "mousedown:Right" $s.last_event

            # --- 4. mouse-up ---
            $raw = Invoke-Dt "mouse-up" @("--key", "on_mouseup", "--button", "left") "mouseup"
            $s = Get-State
            Check "4" "last_event" "mouseup:Left" $s.last_event

            # --- 5. hover in ---
            $raw = Invoke-Dt "move" @("--key", "on_mouseenter") "mouseenter"
            $s = Get-State
            Check "5" "last_event" "mouseenter" $s.last_event

            # --- 6. hover out ---
            $raw = Invoke-Dt "move-leave" @("--key", "on_mouseenter") "mouseleave"
            $s = Get-State
            Check "6" "last_event" "mouseleave" $s.last_event

            # --- 7. mousemove ---
            $raw = Invoke-Dt "mouse-move" @("--key", "on_mousemove") "mousemove"
            $s = Get-State
            Check-StartsWith "7" "last_event starts with mousemove:" "mousemove:" $s.last_event

            # --- 8. key ---
            $before = [int](Get-State).event_count
            $raw = Invoke-Dt "key" @("--key", "on_keydown", "Escape") "key"
            $s = Get-State
            Check "8" "last_event" "keyup:Escape" $s.last_event
            Check "8" "event_count+2" ($before + 2) $s.event_count

            # --- 9. explicit key ---
            $raw = Invoke-Dt "click" @("--key", "explicit-key") "explicit"
            $s = Get-State
            Check "9" "last_event" "explicit" $s.last_event

            # --- 10. input fields ---
            $key = Get-Key "field-typed"
            Check "10.1" "field-typed key non-empty" $true ($key -ne $null -and $key -ne "")
            if ($key) {
                $raw = Invoke-Dt "type" @("--key", $key, "hello") "type-typed"
                $s = Get-State
                Check "10.2" "typed" "hello" $s.typed
            } else {
                Record-Check "10.2" "typed" "hello" $null $false
            }
            $key = Get-Key "field-secret"
            if ($key) {
                $raw = Invoke-Dt "type" @("--key", $key, "s3cr3t") "type-secret"
                $s = Get-State
                Check "10.3" "secret" "s3cr3t" $s.secret
            } else {
                Record-Check "10.3" "secret" "s3cr3t" $null $false
            }
            $s = Get-State
            Check "10.4" "agree unchanged by typing" $false $s.agree
            Check "10.4" "flagged unchanged by typing" $false $s.flagged

            # --- 11. v-model + @click ---
            $raw = Invoke-Dt "click" @("--key", "on_agree_click") "agree-on"
            $s = Get-State
            Check "11.1" "agree" $true $s.agree
            Check "11.1" "last_event" "agree-click" $s.last_event
            Shot "02-agree-on" "agree checkbox checked"
            $raw = Invoke-Dt "click" @("--key", "on_agree_click") "agree-off"
            $s = Get-State
            Check "11.3" "agree after 2nd click" $false $s.agree
            Check "11.3" "last_event" "agree-click" $s.last_event
            $raw = Invoke-Dt "click" @("--key", "on_flagged_click") "flagged-on"
            $s = Get-State
            Check "11.4" "flagged" $true $s.flagged
            Check "11.4" "last_event" "flagged-click" $s.last_event

            # --- 12. dispatch_vmodel without handler ---
            $key = Get-Key "field-plain"
            if ($key) {
                $raw = Invoke-Dt "click" @("--key", $key) "plain"
                $s = Get-State
                Check "12.1" "plain" $true $s.plain
            } else {
                Record-Check "12.1" "plain" $true $null $false
            }
            $key = Get-Key "field-plan-pro"
            if ($key) {
                $raw = Invoke-Dt "click" @("--key", $key) "plan-pro"
                $s = Get-State
                Check "12.2" "plan" "pro" $s.plan
            } else {
                Record-Check "12.2" "plan" "pro" $null $false
            }

            # --- 13. form ---
            $raw = Invoke-Dt "click" @("--key", "on_submit") "submit-empty"
            $s = Get-State
            Check "13.1" "submitted (empty email)" 0 $s.submitted
            Check-NotEquals "13.1" "last_event != submit" "submit" $s.last_event
            $key = Get-Key "field-email"
            if ($key) {
                $raw = Invoke-Dt "type" @("--key", $key, "a@b.c") "type-email"
                $s = Get-State
                Check "13.2" "email" "a@b.c" $s.email
            } else {
                Record-Check "13.2" "email" "a@b.c" $null $false
            }
            Start-Sleep -Milliseconds 400
            $raw = Invoke-Dt "click" @("--key", "on_submit") "submit-valid"
            $s = Get-State
            Check "13.4" "submitted (valid email)" 1 $s.submitted
            Shot "06-form-submitted" "form submitted"

            # --- 14. CSS via layout ---
            $layout = ConvertFrom-Json (Invoke-Dt "layout" @() "layout")
            $key = Get-Key "css-inline"
            $node = Get-ByKey $layout $key
            Check-Within "14.1" "css-inline w=220" 220.0 ($node.w) 1.0
            $key = Get-Key "css-id"
            $node = Get-ByKey $layout $key
            Check-Within "14.2" "css-id w=150" 150.0 ($node.w) 1.0
            $key = Get-Key "css-class"
            $node = Get-ByKey $layout $key
            Check-Within "14.3" "css-class w=140" 140.0 ($node.w) 1.0
            $key = Get-Key "css-external"
            $node = Get-ByKey $layout $key
            Check-Within "14.4" "css-external w=140" 140.0 ($node.w) 1.0
            # Внешний CSS загружен: лог не содержит ошибок загрузки файла.
            $logContent14 = ""
            if ($script:LightLog -and (Test-Path $script:LightLog)) {
                $logContent14 = Read-Log-File $script:LightLog
            }
            $cssErrs = ([regex]::Matches($logContent14, "Не удалось прочитать файл")).Count
            Check "14.4" "no CSS load errors in log" 0 $cssErrs
            $key = Get-Key "css-child"
            $node = Get-ByKey $layout $key
            Check-Gt "14.5" "css-child w>0" 0 $node.w

            # --- 15. icons ---
            $tree = ConvertFrom-Json (Invoke-Dt "tree" @() "tree")
            # Глифы взяты из crates/light-fw-icons/assets/icons.tsv (источник истины):
            # user=f007 search=f002 heart=f004 bell=f0f3 star=f005 check=f00c trash=f1f8 home=f015 eye=f06e
            $iconGlyphs = @{
                "user"   = [char]0xF007
                "search" = [char]0xF002
                "heart"  = [char]0xF004
                "bell"   = [char]0xF0F3
                "star"   = [char]0xF005
                "check"  = [char]0xF00C
                "trash"  = [char]0xF1F8
                "home"   = [char]0xF015
                "eye"    = [char]0xF06E
            }
            $textValues = Get-TextNodes $tree | ForEach-Object { [string]$_.text }
            $found = 0
            $missing = @()
            foreach ($name in @("user", "search", "heart", "bell", "star", "check", "trash", "home", "eye")) {
                $glyph = [string]$iconGlyphs[$name]
                if ($textValues -contains $glyph) { $found++ } else { $missing += $name }
            }
            Check "15.1" "icon glyphs in tree" 9 $found
            if ($missing.Count -gt 0) { $script:Notes += "15.1: missing icons: " + ($missing -join ", ") }
            # Иконки в layout имеют общий ключ "icon" (key у текстовых листьев кастомных
            # элементов — "icon"), поэтому собираем все по ключу.
            $iconNodes = Get-AllByKey $layout "icon"
            Check "15.2" "icon nodes in layout" 9 $iconNodes.Count
            # Высота текста измеряется с учётом DPI окна (ScaledMetrics):
            # при масштабе 200% иконка size=28 имеет h=56. Базовый диапазон
            # [20,40] задан для 100% и умножается на фактический scale окна.
            $dpiScale = [Math]::Round([double]$layout.w / 1200.0, 2)
            if ($dpiScale -le 0.0) { $dpiScale = 1.0 }
            $minIconH = 20.0 * $dpiScale
            $maxIconH = 40.0 * $dpiScale
            $okH = $true
            foreach ($n in $iconNodes) { if (-not ([double]$n.h -ge $minIconH -and [double]$n.h -le $maxIconH)) { $okH = $false; break } }
            Check "15.2" ("icon h in [{0},{1}] (scale={2})" -f $minIconH, $maxIconH, $dpiScale) $true $okH
            $okW = $true
            foreach ($n in $iconNodes) { if (-not ([double]$n.w -gt 0)) { $okW = $false; break } }
            Check "15.3" "icon w>0" $true $okW

            # --- 16. widgets ---
            $raw = Invoke-Dt "move" @("--key", "tooltip_show") "tooltip-show"
            $s = Get-State
            Check "16.1" "show_tooltip" $true $s.show_tooltip
            Shot "03-tooltip" "tooltip visible"
            $raw = Invoke-Dt "move-leave" @("--key", "tooltip_show") "tooltip-hide"
            $s = Get-State
            Check "16.3" "show_tooltip after leave" $false $s.show_tooltip
            $raw = Invoke-Dt "click" @("--key", "open_dialog") "dialog-open"
            $s = Get-State
            Check "16.4" "dialog_open" $true $s.dialog_open
            Shot "04-dialog" "dialog visible"
            $key = Get-Key "dialog-close"
            if ($key) {
                $raw = Invoke-Dt "click" @("--key", $key) "dialog-close"
                $s = Get-State
                Check "16.6" "dialog_open after close" $false $s.dialog_open
            } else {
                $script:Notes += "16.6: aria-label=dialog-close не найден; использован fallback find --tag button --text Закрыть"
                $raw = Invoke-Dt "find" @("--tag", "button", "--text", "Закрыть") "find-dialog-close-fallback"
                $f = $null
                try { $f = ConvertFrom-Json $raw } catch { }
                if ($f -and $f.key) {
                    $raw = Invoke-Dt "click" @("--key", $f.key) "dialog-close-fallback"
                    $s = Get-State
                    Check "16.6" "dialog_open after close" $false $s.dialog_open
                } else {
                    Record-Check "16.6" "dialog_open after close" $false $null $false
                }
            }
            $raw = Invoke-Dt "click" @("--key", "on_toast") "toast"
            Start-Sleep -Milliseconds 500
            $s = Get-State
            Check "16.7" "last_event" "toast" $s.last_event
            Shot "05-toast" "toast visible"
            $layout = ConvertFrom-Json (Invoke-Dt "layout" @() "layout-progress")
            $key = Get-Key "progress-wrap"
            if ($key) {
                $node = Get-ByKey $layout $key
                Check-Within "16.9" "progress-wrap w=240" 240.0 ($node.w) 1.0
                if ($node.children -and $node.children.Count -gt 0) {
                    Check-Within "16.9" "progress-wrap child[0] w=240" 240.0 ($node.children[0].w) 1.0
                } else {
                    Record-Check "16.9" "progress-wrap child[0] w=240" 240.0 $null $false
                }
            } else {
                Record-Check "16.9" "progress-wrap found" $true $false
            }

            # --- 17. diagnostics ---
            $logContent = ""
            if ($script:LightLog -and (Test-Path $script:LightLog)) {
                $logContent = Read-Log-File $script:LightLog
            }
            $bad1 = ([regex]::Matches($logContent, "runtime-шаблон не разобрался")).Count
            $bad2 = ([regex]::Matches($logContent, "runtime parse failed")).Count
            Check "17.1" "no 'runtime-шаблон не разобрался'" 0 $bad1
            Check "17.1" "no 'runtime parse failed'" 0 $bad2
            # D5: настоящий маркер runtime-режима из лога light-dev
            # (`light: runtime-templates enabled (hot HTML reload active)`).
            if ($logContent -match "runtime-templates enabled") {
                Check "17.2" "runtime-templates enabled" $true $true
            } else {
                Record-Check "17.2" "runtime-templates enabled" $true $false
            }
            $s = Get-State
            Check-Ge "17.3" "event_count >= 15" 15 $s.event_count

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
