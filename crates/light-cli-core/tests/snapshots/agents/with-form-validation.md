<!-- light:agents format=1 mode=gui template=2c687958c74b5365 -->
# AGENTS.md — инструкции для AI-агента в этом проекте

Проект: **demo** · Light Framework **0.25.0-rc.1** · Компоненты: form, validation


---

## Правило доказательств (UI/CLI)

Если вы меняете `layout`, `paint`, `init` или `dev`, вы **обязаны** приложить
скриншот или лог успешного запуска (smoke-тест). Код без визуального
подтверждения не принимается. Для `light init` / `light dev` / `light devtools`
это означает: запустить приложение, сделать скриншот через `light devtools shot`
и приложить его к отчёту.

## Documentation-First (Propose & Approve)

- **Читать до правок.** Перед архитектурными изменениями, новыми элементами,
  фичами и правками CLI изучите существующую документацию проекта
  (`docs/ARCHITECTURE.md`, `docs/COMPONENT_MODEL.md`, `docs/guide.md`,
  `docs/cli.md`) — чтобы не нарушить заложенные принципы.
- **Propose & Approve.** Если код требует правок документации, выведите блок
  «📝 Предлагаемые изменения в документации»: точные файлы, разделы, текст
  (или diff). Дождитесь явного «Применяй». Только потом редактируйте `.md`.
- **Никаких «фантомных» фич.** Нельзя описывать то, чего нет в коде, и нельзя
  оставлять упоминания удалённых функций.
- **Проверяйте факты в коде.** Формулировка «должно работать так» из ТЗ/памяти
  — не основание для записи в документы. Сначала `grep`, тест или запуск.

## Стоп-и-спроси при конфликте с существующим кодом

Если файл/функция/структура **уже существует** и имеет семантику, отличную от
ТЗ (или ТЗ её не описывает) — остановитесь и спросите. НЕ переписывать, НЕ
удалять, НЕ создавать параллельную версию (`*_v2.rs`, `new_*.rs`).

**Триггеры:**
1. Файл уже есть, а ТЗ предполагает его «создать» — прочитайте его.
2. Сигнатура/поведение функции не совпадает с ТЗ — `grep` по вызовам.
3. Структура данных уже определена с другими полями — `grep` использования.
4. Тесты уже покрывают поведение, которое ТЗ хочет изменить — тесты = контракт.
5. Несколько кандидатов на «место» (два модуля с похожей ролью) — не угадывать.
6. ТЗ противоречит себе, `AGENTS.md` или `docs/ARCHITECTURE.md` /
   `docs/COMPONENT_MODEL.md`.
7. Изменение меняет публичный контракт (см. «Обратная совместимость»),
   особенно если существующий тест это фиксирует.

**Формат вопроса (обязательный):**

```
## ⚠️ Конфликт: <файл или функция>

**Что есть сейчас:**
- `<путь>` — <1-2 строки семантики>
- Используется в: <вызовы / модули>
- Покрыто тестами: <да/нет, где>

**Что требует ТЗ:** <1-2 строки>

**Варианты:**
A. Расширить существующий (сохранить API, добавить новое).
B. Заменить (сломать обратную совместимость).
C. Создать параллельный (не рекомендуется — дублирование).
D. Другое (опишите).

**Моя рекомендация:** <A/B/C/D + 1 предложение обоснования>.

**Жду решения.** Ничего не меняю до ответа.
```

Логика одна: **не угадывай — уточняй** (для `.md` — Documentation-First, для
UI/CLI — правило доказательств).

## Обратная совместимость

Публичный контракт проекта — всё, из-за чего проект перестаёт собираться или
вести себя как раньше: Rust API (публичные типы, функции, трейты, варианты
`enum`, поля структур), разметка (теги, атрибуты, директивы, семантика `{{ }}` и
`v-*`), события (варианты `Event`, имена `@`-обработчиков, ключи узлов),
протокол DevTools (TCP-команды, JSON-поля), CLI-флаги и коды выхода, формат
`light.config.json`, Cargo-фичи (удаление фичи = разрыв), plugin ABI.

- По умолчанию — **аддитивно**: новое поведение включается новой фичей, новым
  атрибутом или новым вариантом, а не сменой смысла существующего.
- Разрыв требует явного решения пользователя: что ломается, кто пострадает,
  есть ли аддитивная альтернатива, цена миграции. Без «Применяй» разрыв не
  делается.
- Ломающее изменение сопровождается миграцией: запись в `CHANGELOG.md`
  (`### Breaking`), раздел миграции в `docs/guide.md`, по возможности —
  deprecated-путь на один минор.
- Тесты = контракт: существующий тест, падающий из-за «улучшения», — сигнал о
  разрыве; удалять/ослаблять его можно только вместе с решением о разрыве.
- Приватные модули, `pub(crate)`, `doc(hidden)`, раскладка файлов — не
  контракт; но если элемент попал в пример или документацию как публичный —
  он контракт.

## Проектирование через паттерны (patterns-first)

Механизм, который ложится на паттерн (или симбиоз паттернов), реализуется
через него: новый вариант поведения — новая реализация интерфейса, а не
правка `match` в нескольких местах.

1. **Паттерн-проход до ТЗ:** для подсистемы — механизм и 2–3 кандидата (GoF и
   архитектурные: Strategy, State, Command, Observer, Mediator, Chain of
   Responsibility, Template Method, Composite, Decorator, Adapter, Facade,
   Proxy, Factory/Abstract Factory, Builder, Registry, Repository, Plugin).
   Выбор фиксируется в ТЗ.
2. **Раздел «Паттерны» в каждом ТЗ обязателен:** (а) паттерн(ы) и точное
   место (модуль/тип/трейт); (б) отвергнутые альтернативы и причина; (в) какой
   класс изменений становится аддитивным; (г) цена (строки, `dyn`/дженерики,
   аллокации).
3. **Rust-отображение:** композиция + трейт/дженерик, а не имитация
   наследования; закрытый набор — `enum`, открытый — `dyn Trait`/дженерик.
   `dyn` — только для открытого набора; горячий путь (layout/paint/event
   loop) — без лишних аллокаций и боксинга.
4. **Не паттерн ради паттерна:** механизм на ~20 строк без вариантов развития
   — функция/`enum`-ветка; отказ фиксируется в разделе «Паттерны» одной
   строкой с причиной (YAGNI, горячий путь, публичный контракт).
5. **Совместимость:** паттерн не отменяет аддитивность («Обратная
   совместимость»), гейтинг фичами («только используемый код»), минимальный
   дифф, запрет `unwrap`/`panic!` в production и новых зависимостей без
   апрува. Абстракция тестируема: в ТЗ — тесты на каждую роль (вход/выход
   стратегии, переход состояния, команда) и на границу (неверный ввод).

## Стиль кода

- `cargo fmt` (`.rustfmt.toml`), 4 пробела, строка ≤ 100 символов; типы
  `PascalCase`, функции/модули `snake_case`, константы `SCREAMING_SNAKE_CASE`.
- Импорты: `std` → внешние крейты → `crate`.
- Ошибки: в библиотеках `thiserror` (`anyhow` запрещён), в бинарях `anyhow`
  допустим; без `unwrap()`/`expect()` в production.
- Данные: `serde` + `derive`, типизированные структуры вместо
  `serde_json::Value`, строковые параметры — `impl Into<String>`.
- Публичные элементы — с док-комментариями; примеры компилируются (`cargo
  test`). Файл ~500 строк — предел (кроме интеграционных тестов `tests/`).
- Временные файлы — только `target/temp/` (gitignored) или вне репозитория;
  `REPORT-*.md`, дампы и скрипты в корне, `crates/`, `docs/`, `examples/`
  запрещены.

## Золотой путь (CLI)

- Установка: `install.ps1` (Windows, `ssh-keygen` — OpenSSH) / `install.sh`
  (POSIX: `curl`/`wget`, `sha256sum`/`shasum`, `python3`, `tar`/`unzip`,
  `ssh-keygen`); версии `X.Y.Z`/`-alpha.N`/`-beta.N`/`-rc.N`/`latest`;
  фолбэк — `cargo install light`.
- `light init` — флаги `--minimal`/`--headless`/`--template`/`--with`/
  `--offline`/`--online`/`--update-agents`; `--yes` для `init` НЕ существует.
- Золотой путь: `light check --strict --format json` → `light doctor --format json`
  → `light lock --check --json` → `light build --yes` → `light dev --agent
  --detach` → `light devtools`. `light search` сливает встроенный реестр
  (фолбэк при сетевой ошибке); `light add --pre` / автоматический prerelease
  (pre-release) для prerelease-ядра; `light lock` — точные версии из
  `Cargo.lock`, внутренние крейты — не компоненты.
- Плагин: порядок атрибутов `#[component]` → `#[template]` → `#[proxy]`,
  зависимость `linkme = "0.3"`; потребительский крейт обязан перечислить теги в
  `[package.metadata.light.provides].elements` (статика); `light check`
  разрешает `path`-плагин по его метаданным. Указатели: `show_toast` +
  `<toast-container>`, `TableHandle`/`ListHandle` (`thread_local!`), `spawn` +
  `post_update`, multi-window, `light pack`/`store` — в `docs/guide.md`.

## Сборка, линт, тесты

Перед отчётом (локальный минимум):

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-features --release -j 2 --no-fail-fast
```

- У пакета `light` нет lib-таргета: `cargo test -p light --lib` падает.
  Юнит-тесты бинаря: `cargo test -p light --no-default-features -j 2
  --no-fail-fast`.
- Крейт изменён — прогон полный, не `tail` (lib и все тесты; лог в отчёт).
  «0 тестов» ≠ «проверено».
- Новые зависимости — только после апрува.
- Изменили UI (`layout`, `paint`, `runtime`) — smoke: чистый проект,
  `light dev`, окно + текст + DevTools + скриншот.

## Отчёт агента

Обязательно: изменённые файлы, команды и exit code, число тестов и точный
набор фич, smoke/скриншоты с путями, что **не** удалось проверить, найденные
баги/ограничения с путями фикса. Ссылки на доки — в каждом ТЗ.

## Запрещённые практики (в пользовательском проекте)

- ❌ `unwrap()` / `expect()` в production-коде без крайней необходимости;
  `panic!()` для ожидаемых ошибок; `unsafe` без обоснования.
- ❌ Хардкод параметризуемых значений; игнорирование предупреждений
  компилятора и Clippy.
- ❌ Самовольная правка `.md` без апрува (Documentation-First).
- ❌ Публикация при непустом `git status --short`.
- ❌ Переписывание/удаление существующего кода при конфликте с ТЗ; параллельные
  версии (`*_v2.rs`, `new_*.rs`).
- ❌ Процедурная ветка (`match`/`if`) для механизма, который ложится на
  паттерн, без обоснования.
- ❌ Коммит доказательств (`verify/`, `target/temp/`) и `git clean -xfd`.

> ⚠️ **Не читать исходники фреймворка ради синтаксиса.** В пользовательском
> проекте источник истины — этот `AGENTS.md`, `docs/guide.md`
> (https://gifoff.github.io/light/guide.html) и вывод компилятора; `grep` по
> `crates/light-vdom`, `crates/light-macros`, `crates/light-cli-core`
> фреймворка Light для синтаксиса шаблонов запрещён.

---

# Быстрый старт

Самый простой способ создать проект — установить CLI и выбрать шаблон.
Основной путь — single-file установщики из GitHub Release (подпись
fail-closed): `install.ps1` (Windows, `ssh-keygen` — OpenSSH) или
`install.sh` (POSIX, `curl`/`wget`, `sha256sum`/`shasum`, `python3`,
`tar`/`unzip`, `ssh-keygen`); версии — `X.Y.Z`, `X.Y.Z-alpha.N`/
`-beta.N`/`-rc.N` или `latest`. Фолбэк — `cargo install light` (stable).

```bash
cargo install light
light init my-app --template counter
cd my-app
light check --strict --format json   # проверка шаблонов и lock
light dev --agent --detach --no-web  # фоновый запуск + DevTools JSON
light devtools state                 # снимок (schema_version, windows, a11y, widgets)
light build                         # release-сборка + путь к .exe
```

`light init` не имеет флага `--yes`; `--yes` — только для `light build`/
`light dev`/`light add`/`light search`.

Для пустого проекта без шаблона: `light init my-app`. Компоненты подключаются
флагом `--with`: `light init my-app --with form --with validation`.

Шаблон `--template` поддерживает три showcase-приложения: `counter`, `todo` и
`calculator`. Их исходники лежат в каталоге
[`examples/`](https://github.com/gifoff/light/tree/master/examples) — там же есть
`dashboard`, `devtools-demo`, `multi-window` и `async-counter` (запускаются через
`light dev` или `cargo run -p example-…`).

Для пустого проекта без шаблона:

```bash
light init my-app
```

Дополнительные компоненты подключаются флагом `--with`:

```bash
light init my-app --with form --with validation
```

## Вручную

Если CLI не нужен, создайте проект обычным способом.

`Cargo.toml`:

```toml
[package]
name = "my-app"
version = "0.1.0"
edition = "2021"

[dependencies]
light-fw = "0.24"

[features]
dev-mode = ["light-fw/dev-mode"]
```

`src/main.rs`:

```rust
use light_fw::prelude::*;

#[template("templates/app.html")]
#[proxy]
struct App {
    #[default("Мир".to_owned())]
    name: String,
}

impl App {
    fn greet(&self) {
        self.set_name(format!("Привет, {}!", self.name()));
    }
}

fn main() -> light_fw::Result<()> {
    // Использование run_with_config включает поддержку light.config.json
    // и автоматический запуск DevTools (если фича включена).
    light_fw::run_with_config("light.config.json", App::new())
}
```

`templates/app.html`:

```html
<window title="My App" width="480" height="320">
    <div direction="vertical" padding="16">
        <h1>Привет, {{ name }}!</h1>
        <button @click="greet">Поздороваться</button>
    </div>
</window>
```

Запуск (основной — CLI; ручной `cargo` как альтернатива — в
[разделе ниже](#сборка-и-запуск)):

```bash
light dev            # hot-reload + DevTools
# light build        # release-сборка
# cargo run          # альтернатива без CLI (правки HTML не подхватываются)
```

## Сборка и запуск

Основной способ разработки и сборки — CLI Light (`light dev` и `light build`):
он сам вызывает нужные команды `cargo`, следит за файлами, сохраняет состояние
окна и выводит путь к собранному бинарнику. Ручной `cargo` подходит как
альтернатива для тех, кто предпочитает собирать вручную.

### Рекомендуемый: `light dev` / `light build`

| Задача | Команда |
|---|---|
| Разработка (hot-reload HTML/CSS/PNG + `.rs`, DevTools) | `light dev` |
| Разработка + сессия ИИ-агента | `light dev --agent` |
| Остановить запущенный `light dev` | `light dev --stop` |
| Сборка release + путь и размер бинарника | `light build` |

```bash
light dev          # hot-reload; правки HTML/CSS/PNG применяются мгновенно
light build        # cargo build --release, затем показывает путь к .exe
```

- `light dev` — supervisor: собирает бинарник, следит за `templates/` (включая
  вложенные каталоги и `<include>`) и `src/`; правки `.html`, `.css` и `.png` шлют
  `RELOAD_TEMPLATE` (мгновенно, без пересборки), правки `.rs` — инкрементальная
  пересборка и перезапуск с сохранением состояния.
- `light build` — оборачивает `cargo build --release` и после сборки печатает
  путь к бинарнику и его размер. Флаги: `-f form` (фича), `--no-release`
  (debug-сборка), `--yes` (автоустановка недостающих компонентов), `--no`
  (алиас `--no-auto-install`), дополнительные аргументы `cargo` после `--`.
- В неинтерактивном режиме (CI, конвейер, `light dev --agent`) без `--yes`
  недостающие компоненты не устанавливаются: выводится список и `light add`,
  код 1. В TTY — единый промпт с тайм-аутом 30 секунд; `LIGHT_NONINTERACTIVE=1`
  включает неинтерактивный режим.

`light dev` — один экземпляр: повторный запуск останавливает предыдущий
и поднимает новый (последний выигрывает). Порты фиксированы (DevTools 9229, Web UI
9228), без фолбэка. Остановить: `light dev --stop` (идемпотентен; если ничего не
запущено — код 0; чужой процесс на порту 9229 не трогает и не считает ошибкой;
финализирует активную agent-сессию — пишет `summary.md`). `light dev --detach`
ждёт warm-up build и готовности приложения (по умолчанию 120 с, настраивается
`--timeout <SEC>`), печатает JSON с фактическими портами и `session_dir` (если
`--agent`).

### Ручной `cargo` (альтернатива)

Если вы предпочитаете собирать сами, обычный `cargo` тоже работает:

| Задача | Команда |
|---|---|
| Быстрый запуск (debug) | `cargo run` |
| Запуск с DevTools | `cargo run --features dev-mode` |
| Release-сборка | `cargo build --release` |
| Запуск release | `cargo run --release` |

Важная разница: при `cargo run` правки в HTML **не подхватываются** (шаблон
встроен в бинарник на этапе компиляции через `include_str!`), поэтому для
разработки предпочтительнее `light dev`.

### Как скрыть консольное окно в релизе?

По умолчанию Windows-приложение открывает консольное окно (CMD) вместе с GUI.
Чтобы в release-сборке консоль **не появлялась**, добавьте первую строкой в
`src/main.rs`:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
```

Атрибут применяется только в release (`not(debug_assertions)`): в debug-сборке
консоль остаётся — удобно для логов. С версии 0.17.6 ядро Light больше не
пишет отладочные строки (`light: cold start …`, `light: loaded fallback font …`)
в release-сборке — они видны только в debug, так что чистая консоль не нужна.
Все шаблоны `light init` и примеры из `examples/` уже содержат эту строку.

### Как добавить иконку файлу .exe (в Проводнике)?

Атрибут `<window icon="…">` меняет иконку окна и в трее, но **не** иконку файла
`.exe` в Проводнике. Чтобы у самого файла появилась иконка, нужен ресурс Windows
через `winres` + `build.rs`. Необязательный шаг:

1. Положите `app.ico` (32×32 и крупнее) рядом с `src/`.
2. В `[build-dependencies]` манифеста добавьте `winres = "0.1"`.
3. Создайте `build.rs`:

```rust
fn main() {
    if cfg!(target_os = "windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("app.ico");
        res.compile().expect("не удалось скомпилировать ресурсы");
    }
}
```

Пересоберите (`light build`) — иконка появится у `.exe`. Для иконки *окна*
используйте `icon` у `<window>` (см. [guide.md](https://gifoff.github.io/light/guide.html#окно)).

## Дальше

- [Руководство пользователя](https://gifoff.github.io/light/guide.html) — директивы, стили, события и окна.
- [Архитектура](https://gifoff.github.io/light/ARCHITECTURE.html) — как устроен фреймворк.
- [Разработка компонентов](https://gifoff.github.io/light/COMPONENT_AUTHORING.html) — свои элементы и поведения.

---

## UI-тестирование через DevTools

```bash
light dev --agent --detach --no-web   # JSON {ok,pid,devtools_port,web_port,log,log_path,app_pid,supervisor_pid,phase,build_status,app_ready,session_dir}
# подождать 3-5 с, пока откроется окно
light devtools find --tag button --text "+1"   # {key, tag, rect}
light devtools click    --key <key>
light devtools dblclick --key <key>
light devtools mouse-down/ups --key <key> [--button left|right|middle]
light devtools move/move-leave/mouse-move --key <key>
light devtools wheel    --key <key> [--dx N] [--dy N]  # @scroll; +dy = вниз
light devtools type --key <key> "Hello"
light devtools key  --key <key> Enter   # регистр не важен; --named <name> (Space, ArrowUp, …)
light devtools windows / focus <id>     # список окон / активация окна
light devtools select --key <key> --value <v>  # <select>
light devtools set-state <field> <json>
light devtools wait --node <key> / --state <field>=<json>
light devtools find --role <role> --within <key>  # фильтры
light devtools state / tree
light devtools shot --path shots        # shots/<YYYYMMDD_HHMMSS>.png
light devtools session stop             # summary.md
light dev --stop                        # supervisor + приложение + закрыть сессию
```

- **Ключи в runtime-режиме:** ключ = имя обработчика по приоритету `@click` →
  `@dblclick` → `@mousedown` → `@mouseup` → `@mouseenter` → `@mouseleave` →
  `@mousemove` → `@keydown` → `@keyup` → `@scroll` (литеральный `key="…"`
  выигрывает). Позиционные `.0.1` для `click`/`move`/`type` не работают —
  брать ключ из `find`/`tree` (ошибка `type` подсказывает имя обработчика /
  литеральный `key="..."`).
- **Коды возврата:** `ok:false`, неизвестный ключ, нет обработчика, таймаут —
  exit 1 (JSON `error.code`); `find` без совпадений — exit 1
  (`devtools_not_found`); ошибки сервера на `find` — exit 1. Успех — exit 0.
  `find` — AND всех фильтров
  (`--tag`/`--text`/`--role`/`--attr`/`--key`/`--within`). `dev --detach
  --timeout` — жёсткая верхняя граница ожидания готовности.
- **Снимок:** `state`/`tree` — `schema_version`, `windows`, `a11y`, `widgets`,
  `layout`, `select` options (`label`/`value`/`selected`).
- **Сложный обработчик** (`save('x')`, `Dom::…`) без `key="..."` откатывает
  шаблон на static-дерево (hot-reload разметки не работает).
- **`click` — настоящий клик:** невалидная форма поглощает `@click`; сначала
  сделать форму валидной. **`find --tag` не находит Custom-корни** (`<icon>`,
  `<progress>`: `tag == ""`) — искать по `--attr aria-label=…` или глифу.
- **`--detach` без редиректа вывода** (PS 5.1 с `>`/`Tee` вешает пайп); статус —
  `.light/dev-instance.json`; порты фиксированы: DevTools 9229, Web UI 9228.
- **`light dev` и CWD:** бинарник резолвится по имени пакета (`[[bin]]` с другим
  именем ломает hot-reload); процесс наследует CWD запуска —
  `light.config.json`, `assets/`, runtime `<image src>` ищутся от каталога
  запуска, запускать из каталога проекта/примера.
- **`<text>` — поле ввода:** требует `v-model`, не содержит детей; для вывода —
  `<div>`/`<span>` с `{{ поле }}`. **Web UI:** `http://127.0.0.1:9228`
  (`--no-web`, `--web-port`), SSE каждые 500 мс.

### Известные ограничения (актуализировать при изменениях)

- **Данные (`<table>`/`<list>`, v1):** только текст (`Vec<String>`); `source`
  уникален в пределах UI-потока; при смене фильтра скролл клампится; `widget-
  table`/`widget-list` не входят в default-фичи `light-fw-ui`.
- **UI/CLI:** `aria-label` на кастомных элементах теряется;
  `<tooltip>`/`<dialog>`/`<progress>`/`<toast-container>` игнорируют
  `pointer-events`; `<progress>` игнорирует `width`; невалидные `size`/`color`
  у `<icon>` молча игнорируются. (`select` переключается через
  `light devtools select` — ограничение снято в 0.25.0.)

Это ограничения, а не образец для новых фич: фиксировать в отчёте, не «чинить
молча» вне ТЗ.

---

# CLI Light

Версия справочника: **0.24.0** (примеры команд актуальны для `light` 0.24.0+;
ранние примеры из 0.17.0 удалены).

`light` — основной интерфейс работы с проектами Light: инициализация,
разработка, сборка, управление компонентами, публикация.

## Установка

Основной путь — single-file установщики из GitHub Release (подпись
fail-closed, unsigned fallback нет):

```powershell
# Windows: install.ps1 (PowerShell 5.1 / pwsh 7; ssh-keygen — OpenSSH,
# fallback %SystemRoot%\System32\OpenSSH)
.\install.ps1 -Version 0.25.0-rc.1 -InstallDir "$env:LOCALAPPDATA\light\bin"
```

```bash
# POSIX: install.sh (curl/wget, sha256sum/shasum, python3/python, tar/unzip, ssh-keygen)
LIGHT_VERSION=0.25.0-rc.1 sh install.sh
```

Флаги/env: `-Version`/`LIGHT_VERSION` (`X.Y.Z`, `-alpha.N`/`-beta.N`/`-rc.N`,
`latest`), `-InstallDir`/`LIGHT_INSTALL_DIR`, `-RepoUrl`/`LIGHT_REPO_URL`,
`-Target`/`LIGHT_TARGET`, `-AllowedSigners`/`LIGHT_ALLOWED_SIGNERS`.
Скрипты — из release тега (`.../releases/download/vX.Y.Z/install.ps1|install.sh`).
После установки: `light --version`. Фолбэк — `cargo install light` (stable)
или ручной `cargo add`; подробности — в `docs/guide.md` («Установка CLI»).

> **Не путать:** `light init` не имеет флага `--yes` (exit 2 при передаче);
> `--yes` — только для `light build`/`light dev`/`light add`/`light search`.

## Команды

### `light init ИМЯ [--path PATH] [--minimal] [--headless] [--template NAME] [--with COMPONENT] [--offline] [--online] [--update-agents]`

Создаёт новый проект Light (`ИМЯ` — имя проекта и крейта). Флаг `--with`
подключает компоненты (форм, валидации), `--template` — готовый showcase-шаблон,
`--minimal` — не создаёт `.gitignore` и `light.lock`; остальной скелет создаётся
как обычно (`Cargo.toml`, `src/main.rs`, `.cargo/config.toml`, `light.config.json`,
`AGENTS.md`, `templates/…`; для `--headless` — свой набор без GUI-файлов).
`--offline`/`--online` управляют обращением к сети (`--online` переопределяет
`--offline`/`LIGHT_OFFLINE`). `--update-agents` не создаёт проект, а обновляет
`AGENTS.md` в существующем проекте по текущим шаблонам CLI: проект определяется
`--path`, иначе позиционным `ИМЯ` как каталогом, иначе текущим каталогом.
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

### `light dev [ПАКЕТ] [--agent] [--detach] [--stop] [--status] [--wait-ready] [--no-session] [--json] [--quiet] [--verbose] [--clean] [--preserve-state] [--yes] [--no] [--no-web] [--web-port <ПОРТ>] [--timeout <SEC>] [--offline] [--online] [EXTRA...]`

Запускает приложение с горячей перезагрузкой (HTML/CSS/PNG + `.rs`) и сохранением
состояния через DevTools. Перед запуском автоматически проверяет наличие
недостающих компонентов.

- `--agent` — создаёт сессию `.light/agent-sessions/<id>/` для автономного
  тестирования UI через `light devtools` (`actions.jsonl`, `current`);
  `summary.md` пишется при выходе приложения, `light dev --stop`,
  `light devtools session stop`, внешнем kill или вытеснении новым `light dev`.
  При `--detach --agent` сессию создаёт родитель (`session_dir` в JSON), а
  дочерний процесс привязывается к ней;
- `--detach` — **фоновый запуск** (0.21.0; с 0.22.0 — с подтверждением готовности):
  спавнит процесс, ждёт warm-up build и готовности приложения (handshake DevTools
  `PING`→`PONG`, до **120 с** по умолчанию, настраивается через `--timeout <SEC>`), и печатает
  JSON `{ok, pid, devtools_port, web_port, log, log_path, app_pid, supervisor_pid, phase, build_status, app_ready, session_dir}`
  с **фактическими** портами (`web_port: null` при `--no-web`, `session_dir: null`
  без `--agent`). Если запуск не удался — `{"ok":false,…}` (с фактическим
  `build_status`/`phase` из sidecar-снимка; `failed`/`failed` при отсутствии снимка;
  `error`: `build_failed`/`app_failed`/`timeout`/`child_exited`), последние строки
  лога и код 1. Лог: `.light/agent-sessions/dev-detach.log`.
  Остановка: `light dev --stop` (также `light devtools session stop` или
  `taskkill /PID <pid>` (Windows) / `kill -9 <pid>` (Linux/macOS));
- `--verbose` — подробные логи (debounce, hash-dedup, notify events);
- `--clean` — полный сброс кэша dev-сборки перед стартом;
- `--preserve-state` — сохранять `state.json` между всеми запусками;
- `--yes` — устанавливать недостающие компоненты автоматически, не спрашивая;
- `--no` (алиас `--no-auto-install`) — не устанавливать недостающие компоненты
  автоматически: показать список и инструкции `light add`;
- `--no-web` — отключить Web UI DevTools (не запускать HTTP-сервер);
- `--web-port <ПОРТ>` — порт Web UI DevTools (по умолчанию 9228); включает Web UI,
  даже если `dev.devtools.web.enabled=false`. Порт фиксированный, фолбэка нет:
  если занят — код 1 (обход: `--no-web` или другой порт);
- `--timeout <SEC>` — сколько секунд ждать готовности при `--detach`
  (warm-up build + handshake DevTools); диапазон 1..=3600; по умолчанию 120;
  не передаётся в cargo; при `--detach` форвардится дочернему `light dev`;
- `--stop` — остановить запущенный экземпляр `light dev` в текущем проекте
  (supervisor + приложение) по sidecar + lock и выйти. Не затрагивает чужие
  процессы на порту 9229 (не считает их ошибкой). Финализирует активную
  agent-сессию (пишет `summary.md`, относительный путь с `/`). Идемпотентен:
  если ничего не запущено — «нет запущенного экземпляра light dev», код 0;
- дополнительные аргументы (включая `--release`, `--`) передаются в `cargo run` как есть;
- `--status` — показать статус экземпляра `light dev` и выйти (не запускает и
  не останавливает приложение); `--wait-ready` — ждать готовности (опрос sidecar);
  `--no-session` — с `--agent` не создавать и не финализировать agent-сессию
  (`session_dir: null`, sidecar без `session_id`); `--json` — ровно один
  JSON-объект в stdout для `--detach`/`--status`/`--stop`/`--wait-ready`;
  `--quiet` — подавлять спиннер/прогресс и человекочитаемые статусные строки
  (ошибки остаются в stderr, JSON-контракт сохраняется);
- `--offline`/`--online` — обращение к сети при автоустановке компонентов
  (`--online` переопределяет `--offline`/`LIGHT_OFFLINE`).

При `--detach --json` и `--status --json` вывод — один JSON-объект; без `--json`
`--status` печатает человекочитаемый статус в stderr.

**Один экземпляр на порт.** Запуск `light dev` останавливает предыдущий
экземпляр (Light определяется по протоколу DevTools `PING` → `PONG`, а не по
открытости порта) и занимает его место — выигрывает последний запуск; это
действует и для экземпляра из другого проекта. Порты фиксированы: DevTools
`127.0.0.1:9229`, Web UI `127.0.0.1:9228`. Если порт занят не-Light процессом —
код 1 с PID и подсказкой (чужой процесс CLI не убивает). Если приложение не
смогло занять DevTools-порт — код 2. Примечание: `light dev --stop` чужие процессы
на порту 9229 не убивает и не вызывает ошибку — в этом случае возвращает «нет
запущенного экземпляра light dev» (код 0).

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
{"app_pid":12346,"app_ready":true,"build_status":"succeeded","devtools_port":9229,"log":".light/agent-sessions/dev-detach.log","log_path":".light/agent-sessions/dev-detach.log","ok":true,"phase":"ready","pid":12345,"session_dir":null,"supervisor_pid":12345,"web_port":9228}
```

Порты в выводе — фактические (из sidecar); при `--no-web` — `"web_port": null`.
Если фоновый запуск не удался (порт занят, ошибка сборки), выводится
`{"ok":false,…}` с хвостом лога и код возврата 1.

### `light build [ПУТЬ] [-r|--release] [--no-release] [-f FEATURES] [--no-default-features] [--yes] [--no] [--json] [--quiet] [--offline] [--online] [EXTRA...]`

Собирает приложение в release-режиме (`cargo build --release`). Перед сборкой
автоматически проверяет недостающие компоненты. После сборки выводит путь к
бинарному файлу и его размер.

Флаги: `-r`/`--release` (по умолчанию), `--no-release` (debug-сборка),
`-f FEATURES` (включить фичи, через запятую), `--no-default-features`,
`--yes` (устанавливать недостающие компоненты автоматически, не спрашивая),
`--no` (алиас `--no-auto-install`; не устанавливать — показать список и
инструкции `light add`). `--yes` и `--no` взаимоисключающи.
`--json` — ровно один JSON-объект `BuildReport` (`ok`, `total_ms`, `phases[]`,
`binary?`, `size?`, `error?`); `--quiet` — подавлять прогресс/человекочитаемый
статус (ошибки остаются в stderr, итоговые строки о бинарнике сохраняются).
`--offline`/`--online` — обращение к сети при автоустановке компонентов.

```bash
light build              # сборка в текущем каталоге
light build ./my-app     # сборка в другом каталоге
light build -f form      # с фичей "form"
light build --no-release # debug-сборка
```

Дополнительные аргументы после `--` передаются в `cargo build` как есть.

**Политика автоустановки компонентов (0.25.0, `light build` и `light dev`):**

- `--yes` — установить все недостающие компоненты без вопросов; `--no` — не
  устанавливать, показать список и команды `light add <name>`; одновременно
  `--yes` и `--no` передать нельзя (ошибка аргументов, код 2).
- `LIGHT_NONINTERACTIVE=1` (или `true`, регистронезависимо) включает
  неинтерактивный режим для `light build`/`light dev` (на `light add`,
  `light publish` и `light search` не влияет).
- Неинтерактивный запуск (stdin не TTY, `LIGHT_NONINTERACTIVE=1` или
  `light dev --agent`) без `--yes`: печатает список недостающих компонентов и
  `light add <name>`, завершается с кодом 1, не читая stdin и не обращаясь к сети.
- Интерактивный запуск (TTY) без `--yes`/`--no`: единый промпт
  `Установить …? (Y/n):` с тайм-аутом 30 секунд; пустой ответ/`y`/`yes` —
  установка, `n`/тайм-аут/EOF — без установки (для обязательных недостающих
  компонентов — код 1; для доступных тегов-плагинов в `light dev` — предупреждение
  и продолжение сборки).
- `--detach` пробрасывает `--yes`/`--no` дочернему процессу `light dev`.

### `light add КОМПОНЕНТ [версия] [--force] [--pre] [--features <F1,F2>] [--feature <имя>] [--version <VER>] [--dry-run] [--no-verify] [--offline]`

Для проекта с pre-release ядром pre-release версии разрешаются автоматически
(без `--pre`); явный `--version` имеет приоритет. Фича проекта по умолчанию
выводится из имени компонента (`light-fw-ui` → `ui`); `--features` — фичи
самого крейта, `--feature` — фича проекта.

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

`light add` добавляет зависимость, но не дописывает теги плагина/виджета в
`[package.metadata.light.provides].elements` вашего `Cargo.toml` — для
`<icon>`, `<progress>`, `<tooltip>`, `<dialog>`, `<toast-container>`,
`<table>`, `<list>` добавьте используемые теги в манифест вручную (иначе
`#[template]` сообщит «неизвестный элемент»; `light check` при этом уже видит
установленный крейт).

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

Удаляет компонент из проекта. В неинтерактивном режиме (нет TTY) требуется
`--yes`; без него команда печатает план, завершается кодом 1 и подсказывает
`--yes` в сообщении об ошибке. `light remove` также удаляет фичи, опустевшие
после удаления зависимости (включая внешний `cargo remove`), и ссылки на них из
`default`/других фич.

### `light check [--path ПУТЬ] [--strict] [--format text|json]`

Проверяет проект через `cargo metadata`: читает установленные Light-компоненты
из `Cargo.toml`, сканирует `templates/**/*.html` и классифицирует использованные
теги на 5 категорий. Метаданные плагина из `path`-зависимости разрешаются по
его `[package.metadata.light]`; использование валидации (`required`,
`:validator`, `@validate`) учитывается (компонент не «не используется»).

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
При ошибке чтения проекта (путь не существует или в каталоге нет `Cargo.toml`)
— код возврата `1` и сообщение в stderr.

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

### `light update [ПУТЬ] [КОМПОНЕНТ] [--all] [-y|--yes] [--dry-run] [--no-verify]`

Обновляет зависимости Light до последних версий. Без `КОМПОНЕНТ` обновляет все
установленные компоненты (явный аналог — `--all`); с `КОМПОНЕНТ` — только его.
`-y`/`--yes` — без вопросов; `--dry-run` — показать план без изменений;
`--no-verify` — не запускать `cargo check` после обновления. `ПУТЬ` по умолчанию
`.` — каталог проекта (содержит `Cargo.toml`).

### `light doctor [ПУТЬ] [--format text|json] [--offline] [--online]`

Диагностика окружения: версия cargo, наличие компонентов, проблемы.
`--format json` — машиночитаемый вывод; `--offline` — не проверять доступность
сети, `--online` — проверять сеть (переопределяет `--offline`/`LIGHT_OFFLINE`).

### `light info <ИМЯ> [--json] [--path PATH] [--pre] [--offline] [--online]`

Показать метаданные компонента Light (встроенный реестр + crates.io):
версии, совместимость с ядром проекта (`--path`, по умолчанию `.`), фичи.
`--pre` — учитывать pre-release версии; `--offline` — только данные встроенного
реестра, без сети; `--online` — обращаться к сети.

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
В онлайне совпадений встроенного реестра сливаются с результатами crates.io;
при сетевой ошибке встроенный реестр — фолбэк. Встроенные pre-release записи
показываются только с `--pre` или если ядро проекта pre-release.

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

### `light lock [ПУТЬ] [--dry-run] [--check] [--json]`

Создаёт или обновляет файл `light.lock` (формат v2) с версиями компонентов.
Точные версии берутся из `Cargo.lock`; внутренние крейты фреймворка не
компоненты и не попадают в lock. `--dry-run` — показать изменения без записи.
`--check` — проверить `light.lock` без записи (сверка с `Cargo.toml`/`Cargo.lock`
и store); `--json` — JSON-вывод для `--check` (`ok`, `version`, `components`,
аддитивно).

### `light pack`

Подписанные детерминированные пакеты компонентов (`.lightpack`):

- `light pack build <КОМПОНЕНТ> --source-dir <DIR> --version <VER> --light-compat <REQ> --out <OUT> --signing-key <HEX-файл> [--features <F1,F2>] [--tags <T1,T2>] [--date YYYY-MM-DD] [--json]` — построить и подписать пакет;
- `light pack inspect <PATH> [--pubkey <HEX-файл>] [--sig <PATH>] [--json]` — проверить пакет; в JSON на верхнем уровне — `signature_verified`, `checksums_verified`, `compatible` (плюс вложенный `verified`); `--pubkey` по умолчанию из `LIGHT_PACK_PUBKEY` (64 hex), `--sig` по умолчанию `<FILE>.sig`;
- `light pack keygen --out-dir <DIR> [--force] [--json]` — сгенерировать Ed25519-ключ (`pack-signing-key.hex` + `pack-signing-key.pub.hex`); без `--force` существующие файлы не перезаписываются. JSON: `{ok, seed_path, pubkey_path, pubkey}`.

### `light store`

Локальный content-addressed store (источник для `light add` при `--offline`):

- `light store path [--json]` — разрешённый корень store;
- `light store list [--json]` — список сохранённых записей;
- `light store verify [--pubkey <HEX-файл>] [--json]` — проверка записей (`--pubkey` по умолчанию из `LIGHT_PACK_PUBKEY`);
- `light store clean [--dry-run] [--json]` — удалить tmp/осиротевшие записи (`--dry-run` — только отчёт).

### `light capabilities [--json]`

Показать возможности CLI: версия, платформа, Cargo-фичи, TLS-бэкенд, протокол
DevTools и список команд. Без `--json` — человекочитаемый вывод.

```bash
light capabilities            # человекочитаемый вывод
light capabilities --json     # JSON для скриптов
```

JSON-поля: `ok` (`true`), `version`, `platform` (`{os, arch, family}`),
`features` (Cargo-фичи сборки), `backend` (TLS-бэкенд, например `"rustls"`),
`devtools` (`{protocol_version, handshake, commands}` — имена команд протокола
в верхнем регистре), `commands` (список подкоманд `light`), `session`
(`{supported, dir}` — agent-сессии, по умолчанию `".light/agent-sessions"`).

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
| `light devtools find --tag button --text "+1"` | Поиск элемента → ключ + rect; без совпадений — код 1, ошибка `devtools_not_found` |
| `light devtools click --key 0.0.0` | Клик |
| `light devtools move --key tip_trigger` | Триггер `@mouseenter` (0.21.0: работает в runtime-режиме) |
| `light devtools move-leave --key tip_trigger` | Триггер `@mouseleave` (убирает тупик) |
| `light devtools dblclick --key <key>` | Двойной клик (`@dblclick`) |
| `light devtools mouse-down --key <key> [--button left\|right\|middle]` | Нажатие кнопки мыши (`@mousedown`) |
| `light devtools mouse-up --key <key> [--button left\|right\|middle]` | Отпускание кнопки мыши (`@mouseup`) |
| `light devtools mouse-move --key <key>` | Движение курсора над узлом (`@mousemove`, координаты — центр узла) |
| `light devtools wheel --key <key> [--dx N] [--dy N]` | Прокрутка узла (или ближайшего прокручиваемого предка) → `Event::Scroll`; положительные дельты — вниз/вправо |
| `light devtools type --key 0.0.1 "Hello"` | Ввод текста |
| `light devtools key --key 0.0.1 Enter` | Клавиша: `--key <k> <Name>` или `--key <k> --named <name>`; имена: `Enter, Tab, Escape, Space, Backspace, Delete, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Home, End` (CLI — case-insensitive, kebab/compact алиасы; на проводе — точные имена `KEY <key> <Name>`) |
| `light devtools windows [--json]` | Список окон: `{"windows":[{"id","active","rect"}]}` (rect — физические пиксели) |
| `light devtools focus <id> [--json]` | Сделать окно активным по id (`FOCUS <id>`); неизвестный id — код 1, ошибка `devtools_unknown_window` |
| `light devtools select --key <k> --value <v> [--json]` | Выбрать значение `<select>` (`SELECT <key> <value>`) |
| `light devtools set-state <field> <json> [--json]` | Изменить реактивное поле (`SET_STATE <field> <json>`); `ok:true`/`ok:false` — код 0 |
| `light devtools wait --node <key> [--absent] \| --state <field>=<json> [--timeout-ms N] [--interval-ms N] [--json]` | Ожидать узел или значение состояния; по умолчанию таймаут 5000 мс, интервал 100 мс; превышение — код 1, ошибка `devtools_wait_timeout` |
| `light devtools help [--json]` | Справка по командам DevTools (без сети/приложения); `--json` — `{"ok":true,"commands":[...],"examples":[...],"named_keys":[...],"roles":[...]}` |
| `light devtools shot --path shots` | Скриншот → PNG (без `--path` — base64 на stdout) |
| `light devtools session start` | Начать запись сессии |
| `light devtools session stop` | Завершить сессию и записать summary.md; также останавливает запущенный экземпляр `light dev` (best-effort) |

Все подкоманды принимают `--port` (по умолчанию 9229) и `--json` (машино-читаемый вывод). Флаг `--window <id>` (до или после подкоманды; для `session`/`help` игнорируется) задаёт окно-цель: на проводе — префикс `@<id> <COMMAND>` (например, `@2 TREE`, `@2 SELECT city msk`).

`find` фильтруется флагами: `--tag`, `--text` (точный текст), `--attr k=v` (повторяемо), `--role <role>` (роль a11y, например `button`/`textbox`/`combobox`), `--key <key>` (точный ключ), `--within <key>` (поддерево узла с ключом, включая сам узел). Все заданные фильтры — AND. JSON-запрос `find` включает поля `tag`/`text`/`attr`/`role`/`key`/`within`; для опций `<select>` — запрос `{"tag":"option","text":"<label>"}` (или `attr`: `label`/`value`/`selected`) возвращает `{key, tag:"option", value, selected, rect}`. `type`/`click` по позиционному ключу `.0.1` не работают — используйте имя обработчика или литеральный `key="..."`.

`find` без совпадений завершается кодом 1 и ошибкой `devtools_not_found` (на проводе сервер отвечает `null`); `error: unknown window` маппится в `devtools_unknown_window`, прочие ошибки/таймаут/некорректный ответ — в `devtools_bad_response`.

**Коды возврата DevTools (0.25.0):** `ok:false`, неизвестный ключ, нет
обработчика, таймаут или неизвестная команда — exit 1 с JSON-ошибкой
(`error.code` в `snake_case`); успех — exit 0. `find` без совпадений — exit 1 с
`devtools_not_found`; ошибки сервера на `find` (`unknown window`, таймаут,
некорректный ответ) — exit 1. `set-state` с `ok:false` — также
exit 1 (ранее exit 0). `dev --detach --timeout` — жёсткая верхняя граница
ожидания готовности.

#### Поля снимка `state`/`tree`

`light devtools state` (SNAPSHOT) отдаёт JSON с полями: `schema_version` (сейчас `1`), `window_token`, `vdom`, `state`, `layout` (заполняется, когда раскладка известна; `null` — когда её нет), `metrics` (опционально), `windows` (`[{id, active, rect}]`, rect — физические пиксели), `a11y` (`{focused, announcements, focus_log}` — журналы, кольца до 32 записей), `widgets` (эффективные значения `progress`/`tooltips`/`toasts`). Старые снимки без новых полей разбираются как `schema_version: 0`, пустые `windows`, `a11y`/`widgets` — `null`.

`light devtools tree` отдаёт узлы с полем `attrs` — объектом `{name: value}` (включая валидацию: `invalid`, `aria-description`); для `<select>` — `value`, `disabled` и `options` (`{index, key: "<select>#option:<i>", label, value, selected}`).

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
| 0 | Успех (для `light dev --stop` — также «нет запущенного экземпляра`) |
| 1 | Ошибка (напр., отказ от установки компонентов, занятый порт 9228/9229, DevTools-ошибка: `ok:false`/неизвестный ключ/нет обработчика/таймаут) |
| 2 | `light dev`: приложение не смогло занять порт DevTools 9229; ошибки аргументов (clap), включая `light init --yes` |

При `--json` ошибка — JSON-объект `{"ok":false,"error":{"code":"…","message":"…"}}` с кодом ошибки в `snake_case` (например, `devtools_not_running`, `devtools_unknown_window`, `devtools_bad_args`, `devtools_bad_response`, `devtools_not_found`, `devtools_wait_timeout`, `devtools_io`, `devtools_foreign_peer`, `devtools_protocol_unsupported`, `component_not_found`, `not_installed`, `incompatible`, `conflict`, `offline`, `io`, `json`, `toml_parse`, `semver`).


---


## Структура проекта

| Файл / каталог | Назначение |
|---|---|
| `Cargo.toml` | Манифест: `light-fw` (minor-версия Light, см. заголовок файла) + компоненты |
| `src/main.rs` | Точка входа: `#[template("templates/app.html")]` + `#[proxy] struct App` |
| `templates/*.html` | HTML-шаблоны (`<window>`, `<div>`, `<text>`, директивы) |
| `light.config.json` | Профили `dev`/`prod` (DevTools-порт, лог-уровень, реестр) |
| `.cargo/config.toml` | Алиасы `cargo dev` / `cargo prod` |
| `AGENTS.md` | Этот файл: правила агента, быстрый старт, DevTools, CLI, структура |

Ключевые макросы: `#[template("…")]` (привязывает HTML к структуре) и
`#[proxy]` (геттеры/сеттеры полей). Обработчики событий — методы структуры,
вызываемые из шаблона как `@click="name"`.

Если вы подключаете собственные элементы (через `linkme`/plugin-
механизм), добавьте в начало `main.rs`: `use light_fw_ui as _;` —
иначе элементы не регистрируются (известная грабла.
