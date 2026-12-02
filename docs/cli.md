# CLI Light

Версия справочника: **0.21.0** (примеры команд актуальны для `light` 0.21.0-alpha.1+;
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
`--minimal` — только `Cargo.toml` и `src/main.rs`. **`--headless` (0.21.0)** —
порождает проект без GUI: зависимость только `light-fw-core = { version = "0.21", default-features = false }`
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

### `light dev [ПАКЕТ] [--agent] [--verbose] [--clean] [--preserve-state] [--no-auto-install] [--no-web] [--web-port <ПОРТ>] [EXTRA...]`

Запускает приложение с горячей перезагрузкой (HTML + `.rs`) и сохранением
состояния через DevTools. Перед запуском автоматически проверяет наличие
недостающих компонентов.

- `--agent` — создаёт сессию для автономного тестирования UI через `light devtools`;
- `--detach` — **фоновый запуск** (0.21.0): спавнит процесс, печатает JSON
  `{ok, pid, devtools_port, web_port, log}` и сразу возвращает терминал — агент
  может затем использовать `light devtools` (shot / find / click / move / move-leave / state).
  Лог пишется в `.light/agent-sessions/dev-detach.log`. Остановка:
  `light devtools session stop` или `taskkill /PID <pid>` (Windows) / `kill -9 <pid>` (Linux/macOS);
- `--verbose` — подробные логи (debounce, hash-dedup, notify events);
- `--clean` — полный сброс кэша dev-сборки перед стартом;
- `--preserve-state` — сохранять `state.json` между всеми запусками;
- `--no-auto-install` — не устанавливать недостающие компоненты автоматически;
- `--no-web` — отключить Web UI DevTools (не запускать HTTP-сервер);
- `--web-port <ПОРТ>` — порт Web UI DevTools (по умолчанию 9228); включает Web UI,
  даже если `dev.devtools.web.enabled=false`; при занятости порта пробует следующие
  (до +10) и печатает фактический адрес;
- дополнительные аргументы (включая `--release`, `--`) передаются в `cargo run` как есть.

```bash
light dev              # hot-reload
light dev --agent      # + сессия агента
light dev --agent --detach  # фоновый запуск с сессией (JSON + PID, терминал свободен)
light dev --release    # debug-запуск в release-режиме
light dev --no-web     # без Web UI (только TCP DevTools на 9229)
light dev --web-port 8080  # Web UI на кастомном порту
```

Пример вывода `--detach`:

```json
{"ok":true,"pid":12345,"devtools_port":9229,"web_port":9228,"log":".light/agent-sessions/dev-detach.log"}
```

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

### `light add КОМПОНЕНТ [версия] [--force]`

Устанавливает компонент (например, `light-fw-element-form`) в проект:
добавляет зависимость в `Cargo.toml` и включается через мета-фичи.

При конфликте тегов (`provides.elements`) между уже установленным и новым
компонентом команда останавливается: в интерактивном режиме предлагает
выбор (оставить текущий / использовать новый), в неинтерактивном — выдаёт
ошибку. Флаг `--force` разрешает «вытеснение» и фиксирует приоритет в
секции `[plugins]` файла `light.lock`.

```bash
light add light-fw-element-form               # latest версия
light add light-fw-element-form 0.21.0-alpha.2 # конкретная версия
light add light-widget-datepicker --force     # разрешить конфликт по тегам
```

| Флаг              | Значение                                                     |
| ----------------- | ------------------------------------------------------------ |
| `--version <VER>` | Зафиксировать конкретную версию.                             |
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
  - datepicker → light-widget-datepicker ^0.18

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

### `light search ПОДАЧА [--limit N] [--yes] [--json] [--path PATH]`

Поиск Light-компонентов в настраиваемом реестре (по умолчанию crates.io).
Результаты ранжируются: официальный → совпадение имени с запросом → загрузки.

- `--limit N` — максимум результатов (по умолчанию 30);
- `--yes` — неинтерактивный режим: автоматически выбрать первый официальный
  компонент, скачать `.crate`, валидировать `[package.metadata.light]`.
  Выход 0 — `✅ прошёл валидацию`; выход 1 — `❌ отклонён` (фатальная ошибка)
  или «требуется интерактивное подтверждение»;
- `--json` — машино-читаемый вывод (`query`, `registry`, `results[]`);
- `--path PATH` — каталог проекта для проверки `already_installed`.

```bash
light search datepicker            # интерактивный выбор из таблицы
light search datepicker --yes      # авто-выбор + валидация (exit 0/1)
light search light-fw --json       # JSON для скриптов
```

> ⚠️ **Версии**: `light search` и `light add` показывают последнюю
> **stable**-версию компонента (`max_stable_version.or(max_version)`), а не
> pre-release. Alpha-компоненты подключаются через `light init`
> (alpha-диапазон) или явным указанием версии (`light add <компонент> <версия>`).
> Показ pre-release в search/add — флаг `--pre`, цель 0.22.0.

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
| `light devtools type --key 0.0.1 "Hello"` | Ввод текста |
| `light devtools key --key 0.0.1 Enter` | Клавиша (Enter/Tab/Escape) |
| `light devtools shot --path shots` | Скриншот → PNG (без `--path` — base64 на stdout) |
| `light devtools session start` | Начать запись сессии |
| `light devtools session stop` | Завершить сессию, генерировать summary.md |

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
| 1 | Ошибка (напр., отказ от установки компонентов) |
