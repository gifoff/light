# CLI Light

Версия справочника: **0.24.0** (примеры команд актуальны для `light` 0.24.0+;
ранние примеры из 0.17.0 удалены).

`light` — основной интерфейс работы с проектами Light: инициализация,
разработка, сборка, управление компонентами, публикация.

## Установка

```bash
cargo install light
```

## Команды

### `light init ИМЯ [--path PATH] [--minimal] [--headless] [--template NAME] [--with COMPONENT]`

Создаёт новый проект Light (`ИМЯ` — имя проекта и крейта). Флаг `--with`
подключает компоненты (форм, валидации), `--template` — готовый showcase-шаблон,
`--minimal` — не создаёт `.gitignore` и `light.lock`; остальной скелет создаётся
как обычно (`Cargo.toml`, `src/main.rs`, `.cargo/config.toml`, `light.config.json`,
`AGENTS.md`, `templates/…`; для `--headless` — свой набор без GUI-файлов).
**`--headless` (0.21.0)** —
порождает проект без GUI: зависимость только `light-fw-core = { version = "0.24", default-features = false }`
(без winit, без окна), `main.rs` содержит пример с `Property` + `watch` (реактивный
счётчик, подписчик печатает новое значение). Для чистой реактивной логики.

> С версии 0.21.0 `light init` генерирует в корне проекта единый `AGENTS.md`
> (быстрый старт + правила для AI-агента + актуальный CLI-справочник + структура
> проекта) вместо отдельной папки `docs/`. Для headless-проектов DevTools-раздел
> заменяется примечанием о недоступности GUI.

```bash
light init my-app                            # пустой проект
light init my-app --template counter         # шаблон counter
light init my-app --with form --with validation
light init my-headless --headless            # headless-проект (без GUI)
```

Доступные showcase-шаблоны: `counter`, `todo`, `calculator`. Готовые примеры
`dashboard`, `devtools-demo`, `multi-window`, `async-counter` лежат в `examples/`
(запуск — через `light dev` или `cargo run -p example-…`).

### `light dev [ПАКЕТ] [--agent] [--detach] [--stop] [--verbose] [--clean] [--preserve-state] [--no-auto-install] [--no-web] [--web-port <ПОРТ>] [EXTRA...]`

Запускает приложение с горячей перезагрузкой (HTML/CSS/PNG + `.rs`) и сохранением
состояния через DevTools. Перед запуском автоматически проверяет наличие
недостающих компонентов.

- `--agent` — создаёт сессию для автономного тестирования UI через `light devtools`;
- `--detach` — **фоновый запуск** (0.21.0; с 0.22.0 — с подтверждением готовности):
  спавнит процесс, ждёт, пока тот займёт порты и запишет sidecar (до 45 с), и печатает
  JSON `{ok, pid, devtools_port, web_port, log}` с **фактическими** портами
  (`web_port: null` при `--no-web`). Если запуск не удался — `{"ok":false,…}`,
  последние строки лога и код 1. Лог: `.light/agent-sessions/dev-detach.log`.
  Остановка: `light dev --stop` (также `light devtools session stop` или
  `taskkill /PID <pid>` (Windows) / `kill -9 <pid>` (Linux/macOS));
- `--verbose` — подробные логи (debounce, hash-dedup, notify events);
- `--clean` — полный сброс кэша dev-сборки перед стартом;
- `--preserve-state` — сохранять `state.json` между всеми запусками;
- `--no-auto-install` — не устанавливать недостающие компоненты автоматически;
- `--no-web` — отключить Web UI DevTools (не запускать HTTP-сервер);
- `--web-port <ПОРТ>` — порт Web UI DevTools (по умолчанию 9228); включает Web UI,
  даже если `dev.devtools.web.enabled=false`. Порт фиксированный, фолбэка нет:
  если занят — код 1 (обход: `--no-web` или другой порт);
- `--stop` — остановить запущенный экземпляр `light dev` в текущем проекте
  (supervisor + приложение), освободить порты 9228/9229 и выйти. Идемпотентен:
  если ничего не запущено — «нет запущенного экземпляра light dev», код 0;
- дополнительные аргументы (включая `--release`, `--`) передаются в `cargo run` как есть.

**Один экземпляр на порт.** Запуск `light dev` останавливает предыдущий
экземпляр (Light определяется по протоколу DevTools `PING` → `PONG`, а не по
открытости порта) и занимает его место — выигрывает последний запуск; это
действует и для экземпляра из другого проекта. Порты фиксированы: DevTools
`127.0.0.1:9229`, Web UI `127.0.0.1:9228`. Если порт занят не-Light процессом —
код 1 с PID и подсказкой (чужой процесс CLI не убивает). Если приложение не
смогло занять DevTools-порт — код 2.

```bash
light dev              # hot-reload
light dev --agent      # + сессия агента
light dev --agent --detach  # фоновый запуск с сессией (JSON + PID, терминал свободен)
light dev --release    # debug-запуск в release-режиме
light dev --no-web     # без Web UI (только TCP DevTools на 9229)
light dev --web-port 8080  # Web UI на кастомном порту
light dev --stop       # остановить запущенный экземпляр
```

Пример вывода `--detach`:

```json
{"ok":true,"pid":12345,"devtools_port":9229,"web_port":9228,"log":".light/agent-sessions/dev-detach.log"}
```

Порты в выводе — фактические (из sidecar); при `--no-web` — `"web_port": null`.
Если фоновый запуск не удался (порт занят, ошибка сборки), выводится
`{"ok":false,…}` с хвостом лога и код возврата 1.

### `light build [ПУТЬ] [-r|--release] [--no-release] [-f FEATURES] [--no-default-features] [--no-auto-install] [EXTRA...]`

Собирает приложение в release-режиме (`cargo build --release`). Перед сборкой
автоматически проверяет недостающие компоненты. После сборки выводит путь к
бинарному файлу и его размер.

Флаги: `-r`/`--release` (по умолчанию), `--no-release` (debug-сборка),
`-f FEATURES` (включить фичи, через запятую), `--no-default-features`,
`--no-auto-install` (не устанавливать недостающие компоненты автоматически).

```bash
light build              # сборка в текущем каталоге
light build ./my-app     # сборка в другом каталоге
light build -f form      # с фичей "form"
light build --no-release # debug-сборка
```

Дополнительные аргументы после `--` передаются в `cargo build` как есть.

### `light add КОМПОНЕНТ [версия] [--force] [--pre]`

Устанавливает компонент (например, `light-fw-element-form`) в проект:
добавляет зависимость в `Cargo.toml` и включается через мета-фичи.

При конфликте тегов (`provides.elements`) между уже установленным и новым
компонентом команда останавливается: в интерактивном режиме предлагает
выбор (оставить текущий / использовать новый), в неинтерактивном — выдаёт
ошибку. Флаг `--force` разрешает «вытеснение» и фиксирует приоритет в
секции `[plugins]` файла `light.lock`.

Если в шаблонах проекта используются элементы компонента, доступные только
через его Cargo-фичи (например, `<list>` → `widget-list` у `light-fw-ui`),
`light add` автоматически добавляет нужные фичи к зависимости; явные
`--features` сохраняются. Для уже установленного компонента недостающие фичи
дописываются в существующую зависимость `Cargo.toml` (`light.lock` не
переписывается); если фича уже активна, команда ничего не меняет.

```bash
light add light-fw-element-form               # latest версия
light add light-fw-element-form 0.24.0 # конкретная версия
light add light-widget-datepicker --force     # разрешить конфликт по тегам
light add light-fw-ui --features widget-list  # фича крейта-компонента
```

| Флаг              | Значение                                                     |
| ----------------- | ------------------------------------------------------------ |
| `--version <VER>` | Зафиксировать конкретную версию.                             |
| `--pre`           | Разрешить автоматический выбор pre-release версии (по умолчанию только stable); явный `--version` имеет приоритет. |
| `--features <F1,F2>` | Фичи **крейта-компонента** (через запятую), например `--features widget-list`; авто-фичи по шаблонам добавляются автоматически. |
| `--feature <имя>` | Какую **фичу проекта** включить для зависимости (по умолчанию — выведенную из имени компонента). |
| `--force`         | Разрешить «вытеснение» при конфликте по тегам элемента; приоритет фиксируется в `light.lock`. |

### `light remove КОМПОНЕНТ`

Удаляет компонент из проекта.

### `light check [--path ПУТЬ] [--strict] [--format text|json]`

Проверяет проект через `cargo metadata`: читает установленные Light-компоненты
из `Cargo.toml`, сканирует `templates/**/*.html` и классифицирует использованные
теги на 5 категорий:

- 🟢 **Установлено** — компоненты в `Cargo.toml`;
- 🟡 **Доступно (установить)** — тег из bundled-реестра, но компонент не подключён;
- 🔴 **Неизвестно** — тег не из стандартных HTML, не установлен и не в bundled-реестре
  (нужен плагин или кастомный элемент);
- 🗑 **Не используется** — компонент подключён, но его элементы/атрибуты/директивы
  не встречаются в шаблонах;
- ⚠️ **Конфликты** — два и более установленных компонентов предоставляют один и тот же тег.

Флаг `--strict` возвращает код 1, если есть «Доступно», «Неизвестно» или
«Конфликты». «Установлено» и «Не используется» **не** делают проверку проваленной.

Если элемент предоставляется компонентом, но выключен фичами зависимости
(`default-features = false` без нужной фичи), тег классифицируется как
**Доступно** с подсказкой нужной фичи:

```
  - <list> → light-fw-ui ^0.24 (фича `widget-list`: light add light-fw-ui --features widget-list)
```

`<table>` и `<dialog>` — стандартные теги ядра: они не попадают ни в
«Доступно», ни в «Неизвестно», даже если фича компонента выключена.
В `--format json` каждый элемент `available[]` содержит аддитивные поля
`feature` (имя фичи крейта или `null`) и `command` (готовая команда
`light add … --features …` или `null`).

| Флаг            | Значение                                                       |
| --------------- | -------------------------------------------------------------- |
| `--path ПУТЬ`   | Каталог проекта (по умолчанию `.`).                            |
| `--format text` | Человекочитаемый отчёт (по умолчанию).                        |
| `--format json` | Машиночитаемый отчёт для CI.                                   |
| `--strict`      | Доступные/неизвестные/конфликты считать ошибкой (код 1).      |

Код возврата: `1`, если есть «Доступно», «Неизвестно» или «Конфликты» и задан
`--strict`; иначе `0`.

```bash
light check                    # отчёт по текущему каталогу
light check --path ../proj    # указанный каталог
light check --strict           # для CI: недоступные/неизвестные → exit 1
light check --format json      # машиночитаемый вывод
```

Пример вывода (text):

```
🟢 Установлено:
  - light-fw-element-form 0.17.0 (elements: select, checkbox, radio, option)

🟡 Доступно (установить):
  - datepicker → light-widget-datepicker ^0.24

🔴 Неизвестно (нужен плагин или кастомный элемент):
  - my-custom-tag

🗑 Не используется (можно убрать из Cargo.toml):
  - light-fw-behavior-validation 0.17.0

⚠️ Конфликты:
  - datepicker: light-widget-datepicker, light-fw-datepicker
    (оба компонента предоставляют <datepicker>; выберите один)
```

### `light update [--all]`

Обновляет зависимости Light до последних версий.

### `light doctor`

Диагностика окружения: версия cargo, наличие компонентов, проблемы.

### `light publish [ПАКЕТ]`

Публикует крейт на crates.io. Требует чистый `git status` и настроенный
`CARGO_REGISTRY_TOKEN`.

```bash
light publish                       # весь воркспейс
light publish light-fw-element-form # один крейт
light publish --yes --skip-gates    # без вопросов, без pre-flight гейтов
light publish --no-verify           # не запускать cargo verify (по умолчанию)
```

### `light search ПОДАЧА [--limit N] [--yes] [--json] [--pre] [--path PATH]`

Поиск Light-компонентов в настраиваемом реестре (по умолчанию crates.io).
Результаты ранжируются: официальный → совпадение имени с запросом → загрузки.

- `--limit N` — максимум результатов (по умолчанию 30);
- `--yes` — неинтерактивный режим: автоматически выбрать первый официальный
  компонент, скачать `.crate`, валидировать `[package.metadata.light]`.
  Выход 0 — `✅ прошёл валидацию`; выход 1 — `❌ отклонён` (фатальная ошибка)
  или «требуется интерактивное подтверждение»;
- `--json` — машино-читаемый вывод (`query`, `registry`, `pre`, `results[]`);
- `--pre` — учитывать pre-release версии (по умолчанию только stable);
- `--path PATH` — каталог проекта для проверки `already_installed`.

В таблице результатов есть колонка `FEATURES` с подсказками фич крейта из
встроенного реестра (`--features widget-list (list); --features widget-progress (progress); …`);
интерактивный выбор и `--yes`/автовыбор тоже показывают эти подсказки.
В `--json`-выводе каждый элемент `results[]` содержит аддитивное поле
`feature_hints` — массив объектов `{feature, elements, command}` (пустой для
крейтов вне встроенного реестра).

```bash
light search datepicker            # интерактивный выбор из таблицы
light search datepicker --yes      # авто-выбор + валидация (exit 0/1)
light search light-fw --json       # JSON для скриптов
```

> ⚠️ **Версии**: по умолчанию `light search` и `light add` используют только
> стабильные версии; в поиске записи без валидной stable-версии пропускаются.
> Флаг `--pre` (search/add, 0.24.0+) включает pre-release версии в поиск и в
> автовыбор версии. В `--json`-выводе `light search` добавлено аддитивное поле
> `"pre": bool`. В `light add` yanked-версии всегда исключаются (через
> `versions[]`); поиск crates.io не отдаёт признак yanked. Явный `--version`
> имеет приоритет над `--pre`.

### `light vendor [ПУТЬ] [--dry-run] [--offline]`

Копирует исходники компонентов в локальный каталог (по умолчанию `vendor/`)
для офлайн-модификации. Флаг `--dry-run` показывает план без копирования,
`--offline` — режим без сети.

### `light lock`

Создаёт или обновляет файл `light.lock` с версиями компонентов.

### `light suggest`

Подсказывает, какие компоненты стоит добавить в проект (на основе шаблонов).

### `light devtools`

Инструменты для автономного тестирования UI (работает при запущенном
`light dev --agent`):

| Команда | Описание |
|---|---|
| `light devtools tree` | Дерево VDOM (ключи, теги, текст, дети) |
| `light devtools layout` | Плоская раскладка с rect x,y,w,h |
| `light devtools state` | JSON-состояние приложения |
| `light devtools find --tag button --text "+1"` | Поиск элемента → ключ + rect |
| `light devtools click --key 0.0.0` | Клик |
| `light devtools move --key tip_trigger` | Триггер `@mouseenter` (0.21.0: работает в runtime-режиме) |
| `light devtools move-leave --key tip_trigger` | Триггер `@mouseleave` (убирает тупик) |
| `light devtools dblclick --key <key>` | Двойной клик (`@dblclick`) |
| `light devtools mouse-down --key <key> [--button left\|right\|middle]` | Нажатие кнопки мыши (`@mousedown`) |
| `light devtools mouse-up --key <key> [--button left\|right\|middle]` | Отпускание кнопки мыши (`@mouseup`) |
| `light devtools mouse-move --key <key>` | Движение курсора над узлом (`@mousemove`, координаты — центр узла) |
| `light devtools wheel --key <key> [--dx N] [--dy N]` | Прокрутка узла (или ближайшего прокручиваемого предка) → `Event::Scroll`; положительные дельты — вниз/вправо |
| `light devtools type --key 0.0.1 "Hello"` | Ввод текста |
| `light devtools key --key 0.0.1 Enter` | Клавиша (Enter/Tab/Escape) |
| `light devtools shot --path shots` | Скриншот → PNG (без `--path` — base64 на stdout) |
| `light devtools session start` | Начать запись сессии |
| `light devtools session stop` | Завершить сессию и записать summary.md; также останавливает запущенный экземпляр `light dev` (best-effort) |

Все подкоманды принимают `--port` (по умолчанию 9229) и `--json` (машино-читаемый вывод).

## Автоматическая проверка компонентов

Перед `light dev` и `light build` CLI сканирует шаблоны проекта и проверяет,
все ли используемые компоненты установлены. Если найдены недостающие:

```
⚠️ Обнаружены недостающие компоненты:
   - light-fw-element-form (для <select>)
   - light-fw-behavior-validation (для required)
Установить их автоматически? (Y/n):
```

При ответе `Y` (или пустой строке) компоненты устанавливаются автоматически
(как `light add`). При `n` выводятся ручные инструкции и команда завершается
с кодом 1.

## Коды возврата

| Код | Значение |
|---|---|
| 0 | Успех |
| 1 | Ошибка (напр., отказ от установки компонентов, занятый порт 9228/9229) |
| 2 | `light dev`: приложение не смогло занять порт DevTools 9229 |
