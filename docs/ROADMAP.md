# Roadmap Light

## Версия 0.2 – 0.10.3
*(Исторические этапы: создание CLI, компонентной модели, softbuffer, миграция на новую архитектуру).*

## Версия 0.14.0 (выполнено)

- Hot Reload: `light dev` — .rs rebuild + swap, HTML-перезагрузка без
  пересборки ✓.
- `#[default(expr)]` в `#[proxy]` ✓.
- DevTools TCP-сервер (127.0.0.1:9229): SNAPSHOT, CLICK, PING, QUIT ✓.
- `light.config.json` с профилями dev/prod ✓.
- Пример `examples/devtools-demo` ✓.

## Версия 0.15.0 (выполнено)

- `DeferredMinimize`, `WindowGeometry.minimized` ✓.
- Env vars для supervisor: `LIGHT_STATE_FILE`, `LIGHT_WINDOW_FILE`,
  `LIGHT_RESUME_FROM_SWAP`, `LIGHT_SWAP` ✓.
- `#[transient]` удалён → computed-методы `impl App` ✓.
- `light dev`: geometry при swap, user close удаляет state+window,
  `--preserve-state` ✓.
- Кириллица/пробелы, `parse_align_items("center")`, `eval_field` методы ✓.

## Версия 0.15.1 (выполнено)

- Backward-compat fix: компиляция примеров с дефолтными фичами ✓.
- Drift-фикс: `last_applied_geometry` вместо `outer_position()` ✓.
- Graceful `SAVE_ALL` перед kill при hot-swap ✓.
- CI: `build-default` джоб, `CARGO_BUILD_JOBS=1` на Windows ✓.

## Версия 0.15.2 – 0.15.5 (выполнено)

- **0.15.2**: Fix `light init` использует `run_with_config` и `dev-mode` feature ✓.
- **0.15.3**: Удален debug-спам `[save]` и `[moved]`, auto-detect пакета в `light dev` ✓.
- **0.15.4**: Auto-invalidate для `light dev` (отслеживание версии) ✓.
- **0.15.5**: Отключено принудительное растягивание Column по `width=100%` (фикс центрирования текста) ✓.

## Версия 0.16.0 (выполнено) — Agentic DevTools

**Цель:** сделать Light удобным для автономной разработки с помощью ИИ-агентов (OpenCode, Cursor, Copilot Workspace). Агент должен уметь «увидеть» окно, «потрогать» UI и получить готовый стек действий для анализа.

### 1. CLI-инструменты для управления приложением (Headless)

Команды `light devtools …` взаимодействуют с запущенным приложением через
DevTools TCP-порт (`127.0.0.1`, по умолчанию 9229; все принимают `--port` и
`--json`):

- `light devtools shot [--path <dir>]` — скриншот активного окна (PNG; при
  `--path` файл сохраняется в каталог, иначе выводится base64) ✓.
- `light devtools click --key <key>` — симулировать клик по ключу узла ✓.
- `light devtools type --key <key> "text"` — ввести текст в поле ✓.
- `light devtools key --key <key> Enter|Tab|Escape` — отправить именованную
  клавишу фокусному узлу ✓.
- `light devtools state` — JSON-снимок реактивного состояния (SNAPSHOT) ✓.
- `light devtools tree` — JSON-дерево VDOM (ключи, теги, текст, дети) ✓.
- `light devtools layout` — плоское дерево раскладки с rect x,y,w,h ✓.
- `light devtools find --tag <t> --text <s> --attr k=v` — найти элемент по
  тегу/тексту/атрибутам и вернуть его ключ + координаты ✓.
- `light devtools session start|stop` — управление session recorder ✓.

> Замечание: флаг `--coords` из черновика ТЗ намеренно **не реализован**
> (анти-фантом-фича); позиционирование идёт только по стабильным ключам узлов.

### 2. Action Log & Session Recorder

При использовании любой команды `light devtools …` автоматически:

- Создаётся уникальная сессия в `.light/agent-sessions/<timestamp>_<rand>/`
  (создаётся `session start`; при `light dev --agent` — автоматически) ✓.
- В неё пишутся:
  - `actions.jsonl` — последовательность действий (время, команда, аргументы,
    результат, ссылка на скриншот) ✓.
  - `screenshots/` — PNG-скриншоты (команда `shot` сохраняет их и
    автоматически дописывает ссылку) ✓.
  - `state/` — снимки состояния и VDOM на каждом шаге ✓.
- В конце (`session stop`) генерируется `summary.md` с датой, числом
  Actions/Screenshots и нумерованной хроникой команд ✓.

### 3. Интеграция с `light dev`

- Команда `light dev --agent` автоматически создаёт сессию до запуска,
  логирует все команды DevTools во время работы приложения и генерирует
  `summary.md` при выходе процесса ✓.
- Агент читает `.light/agent-sessions/<id>/summary.md` и прикладывает
  скриншоты из `screenshots/` к отчёту ✓.

### 4. Документация (выполнено)

- `AGENTS.md`: раздел «Testing UI with DevTools» — как агенту видеть/трогать
  UI и читать сессию ✓.
- `docs/guide.md`: раздел «Автоматизированное тестирование с ИИ» ✓.
- `README.md`: упоминание «Agent-friendly DevTools» ✓.

---

## Версия 0.18.0 (выполнено) — Web UI DevTools

- **Web UI DevTools**: браузерный интерфейс для инспекции VDOM, State и логов ✓.
- Крейт `light-fw-devtools-web` (tiny_http, без tokio/axum/tungstenite), HTTP 127.0.0.1:9228 + SSE (500 мс) ✓.
- Флаги `light dev --no-web` и `--web-port <ПОРТ>` ✓.
- Конфиг `dev.devtools.web.{enabled, port}` в `light.config.json`, приоритет флагов > конфиг > дефолт, fallback порта +1..+10 ✓ (удалён в 0.22.0: порты фиксированные, занят → ошибка).
- Визуализация дерева VDOM (ключи, теги, текст, дети) + панель State (SNAPSHOT) + Event Log ✓.
- Команды из браузера: Click selected, Screenshot (base64), Refresh ✓.
- JSON-контракт: HTTP → `{ok, result}`, SSE → `{kind, data}` ✓.

---

## Версия 0.19.0 (выполнено) — Plugin API v1

- **Plugin API**: `CustomElement` trait, `linkme`-реестр, `NodeKind::Custom`, runtime `on_event` dispatch ✓.
- Макрос `#[component(tag = "...")]` для регистрации кастомных тегов ✓.
- `light check`: 5 категорий (установлено, доступно, неизвестно, не используется, конфликты) ✓.
- `light add --force` + разрешение конфликтов в `light.lock` ✓.
- Auto-discovery кастомных тегов в `light dev` (TTY/non-TTY/`--no-auto-install`) ✓.
- Пример `examples/plugin-demo` (`<datepicker />`) ✓.
- Документация: `docs/cli.md`, `docs/guide.md`, `AGENTS.md` ✓.

---

## Версия 0.20.0+ — Ядро и расширяемость

- **Fix Layout**: Полная поддержка flexbox-модели для текстовых узлов и вложенных контейнеров (баг с `<div>` внутри `align-items="center"`).

## Версия 0.20.0 — Headless Mode & Modularity (Модульность и работа без GUI)

*Цель: разделить логику (VDOM, реактивность) и отрисовку (окно).*

- **Headless Mode**: Возможность сборки `light-fw-core` без `winit` и `softbuffer` (фича `headless`).
- **API для рендеринга**: Публичный метод для получения VDOM в виде строки (для SSR) или JSON (для тестов/агентов).
- **Вынос графики**: `softbuffer` / `wgpu` в отдельный крейт `light-fw-gui`. Ядро не знает о GUI.
- **Тестирование без окон**: Возможность запускать UI-компоненты в headless-режиме через `light test`.
- [x] Этап 1: скелет 5 новых крейтов (light-reactivity, light-vdom,
      light-gui, light-render-cpu, light-render-gpu) + workspace + зависимости.
- [x] Этап 2: перенос реактивности (src/reactive/ → light-reactivity).
- [x] Этап 3: перенос VDOM + layout (vdom.rs, layout.rs, dom.rs → light-vdom).
- [x] Этап 4: перенос окна + a11y (window/, control.rs, a11y/ → light-gui).
- [x] Этап 5: перенос CPU-рендера (render/softbuffer.rs, window/paint.rs → light-render-cpu).
- [x] Этап 6: перенос GPU-рендера (render/wgpu.rs → light-render-gpu).
- [x] Этап 7: `light-fw` становится фасадом, `light-fw-core` помечен deprecated.

---

## Версия 0.21.0 (выполнено) — UI Foundation: Widgets & Overlays

*Цель: базовые виджеты и оверлеи. CSS-скоуп перенесён в 0.22.0 — версия вышла
без него, чтобы не задерживать виджеты.*

- **Базовые виджеты** (через Plugin API): Tooltip, Toast, Dialog (Modal/Alert),
  ProgressBar ✓.
- **Оверлеи**: z-порядок, `pointer-events`, абсолютное позиционирование
  `top/right/bottom/left`, форс-инвалидация toast/tooltip ✓.
- **CLI/инфраструктура**: настраиваемый реестр, `light search --yes/--json`,
  `init --headless`, `dev --detach`, единый `AGENTS.md` ✓.

---

## Версия 0.22.0 (выполнено) — CSS Foundation & Icons

*Цель: закрыть CSS-обещание 0.21.0 (перенесено, т.к. 0.21.0 вышел без CSS).*

- **CSS-каскады** ✅ (compile-time): `<style>`-блок и внешний `.css`;
  селекторы по стандартной CSS-семантике (`tag`, `.class`, `#id`, составные,
  потомки/дети); каскад со специфичностью; инлайн-атрибуты имеют приоритет;
  маппинг на существующий `Style`; ошибки на неизвестные свойства.
- **Внешние стили** ✅ (compile-time и runtime): подключение `.css` (через
  `<link rel="stylesheet">`); hot-reload `.css`, вложенных `<include>` и
  `.png` в `light dev` — без пересборки.
- **Новый крейт `light-fw-css`**: токенайзер, парсер селекторов/деклараций,
  `StylePatch` и специфичность; без зависимостей от `light-vdom` (его
  используют и `light-macros`, и `light-vdom`).
- **Иконки** ✅: `<icon name="..." />` — отдельный крейт-плагин `light-fw-icons`
  (как `light-fw-ui`), не встроенный в ядро: шрифт набора под SIL OFL 1.1,
  глифы — CC BY 4.0 (полная атрибуция — `NOTICE.md` крейта), 1001 имя из
  `icons.tsv`; ядро получает только generic-хук «дополнительные шрифты»
  (`EXTRA_FONTS` в `light-gui`), знаний об иконках в ядре нет.
- **Оба пути**: статический codegen (`light-macros`) и `runtime-templates`,
  покрыты тестами.
- **Фазы**: 1) `light-fw-css` (парсер/AST/`StylePatch`) ✅, 2) каскад на
  compile-time ✅, 3) каскад в runtime + hot-reload `.css`/`<include>`/`.png` ✅,
  4) `light-fw-icons` ✅, 5) E2E всех виджетов и событий со скриншотами «до/после» ✅.
- **Один экземпляр `light dev`** ✅: последний запуск останавливает предыдущий
  (определение по `PING` → `PONG`, `SHUTDOWN`), фиксированные порты
  (9229 DevTools / 9228 Web, без фолбэка), `light dev --stop` (идемпотентен),
  код 1 при занятом чужим порту, код 2 если приложение не заняло DevTools.

---

## Версия 0.23.0 — Data & Metrics (выполнено)

*Правило версии: только аддитивные изменения. Разрыв контракта — отдельное
решение и миграция, а не «попутный рефакторинг» (`AGENTS.md`, правило 3).*

Цель: таблицы и списки как компоненты с виртуализацией данных и UI, плюс
метрики производительности в DevTools.

**Фазы (порядок = коммиты):**

1. **Ядро, прокрутка**: `Event::Scroll(ScrollInfo)` + `@scroll` (static и
   runtime; в приоритете ключей — после `@keyup`); `EventCtx::target`;
   адресация плагинов по ключу (корень дерева плагина = ключ тега,
   `Layout::ancestor_keys`); `Scroll` только при пользовательской прокрутке
   (кламп/`redraw` — без события); `light devtools wheel --key --dx --dy`.
2. **Данные**: `VirtualList` (чистая математика) + `TableHandle<T>` /
   `ListHandle<T>` (typed mapper, thread-local registry на `Weak`); режимы
   `virtual` / `pages` / `infinite`; `on_load_more` / `on_row_click` /
   `on_sort` / `on_page`.
3. **Компоненты**: `<table>` и `<list>` (фичи `widget-table` / `widget-list`
   в `light-fw-ui`): заголовок, виртуализированный скроллер, пады сверху/снизу,
   пустое состояние, футер пагинации. Поиск — внешний `<text v-model>` +
   `:filter` (локально мгновенно, серверно — `watch` + `set_rows`).
   Б-UI (выполнено): 12-колонковая сетка `column-spans`, слоты
   `slot="header"`/`slot="footer"`, `pagination="header|footer|none"`,
   встроенная тема.
4. **Пример и E2E**: `examples/data-table` (10 000 строк, фильтр, клик по
   строке, infinite-список), `scripts/e2e-data-table.ps1` (44 проверки),
   регресс `e2e-widgets` 73/73.
5. **Метрики**: FPS / frame / click / diff / layout в DevTools snapshot и
   панель Web UI; новых TCP-команд нет. ✅

**Не входит в 0.23.0** (перенесено в 0.24.0+): интерполяция-выражения
`{{ }}`, runtime-`v-for`, `--pre` у `search`/`add`, настоящий semver в
vdom-матчере (T17), горизонтальная прокрутка таблиц, встроенное поле поиска
внутри виджета, sticky-заголовок.

**Ограничения v1**: ячейки и элементы списка — только текст (`Vec<String>`);
`source` уникален в пределах UI-потока (multi-window — разные id); при смене
фильтра скролл клампится, а не сбрасывается в начало.

## Версия 0.24.0+ — Expressions & Ecosystem

- **Интерполяция-выражения**: `{{ count + quantity(count) + 1 }}`,
  `{{ cond ? a : null }}`, то же в `v-if`/`:attr`. Static — компиляция
  Rust-выражения по белому списку `syn::Expr` (типы проверяет rustc, ошибки —
  с позицией в шаблоне); `a ? b : c` транслируется в `if a { b } else { c }`
  (лениво, без двойного вычисления), `null` в тексте рендерится пустой строкой,
  `null` в `:attr` опускает атрибут (паритет с Vue). Runtime — интерпретатор
  подмножества (литералы, пути, арифметика, сравнения, тернарник), вызовы
  методов — после отдельного реестра `eval_method`, иначе `warn!` +
  static-фолбэк.
- **Quick wins (перенесены из 0.22.0/0.23.0)**: `--pre` для `search`/`add`,
  настоящий semver в vdom-матчере (T17).
- **Кросс-компиляция ✅ (S5, 0.24.0)**: job `cross-check` — CI-матрица
  compile-check под Linux (gnu/musl/aarch64), macOS (arm64/x86_64) и cross-clippy
  unix-кода с Windows (`light-fw-cli-core`, `light-gui`); `fail-fast: false`,
  `max-parallel: 1` (macOS capacity).
- **Каталог компонентов**: развитие `light search` и `light check`.
- **Фиче-зависимые подсказки реестра ✅ (S4, 0.24.0)**: в записи
  `registry.toml` добавлено поле `features` (карта «Cargo-фича → элементы»,
  ключ `default` — элементы при включённых default-фичах); `light check`,
  `light add` и `light search` используют его как единый источник
  (выключенная фича → `available` с подсказкой `--features`, авто-фичи по
  шаблонам и дополнение уже установленной зависимости, колонка `FEATURES` и
  `feature_hints` в JSON). `registry.toml` синхронизирован с
  `provides.elements` `light-fw-ui` (`table`/`list`), drift-guard проверяет
  карту фич и элементов.

---

## Версия 0.25.0 — Поставка и DX (выполнено)

*Основание: тест «Путь нового пользователя (Light 0.23.0)» — 3 чистых прогона,
48 фич: 36 PASS / 12 PARTIAL / 0 FAIL; 13 багов BUG-01…BUG-13. Проблемы
среды/оснастки (ENV-01…ENV-03) в объём не входят.*

*Цель: предсказуемая поставка (один файл, паки, офлайн), закрытие всех 13
багов и снятие трения для человека и AI-агента. crates.io и `cargo install`
остаются поддерживаемым fallback-путём; существующие проекты и `Cargo.lock`
не ломаются.*

**A. Поставка и компоненты.**

- **A1. Дерево зависимостей CLI**: тяжёлые зависимости (HTTP/TLS, `tiny_http`,
  web-DevTools) — за опциональные фичи; бюджет числа крейтов в CI (цель —
  ≤ 60 вместо ~196).
- **A2. Пребилт CLI одним файлом**: CI-матрица
  (Windows x64/arm64, Linux gnu/musl x64/arm64, macOS x64/arm64), артефакт +
  `SHA256SUMS` + подпись манифеста, `install.ps1`/`install.sh`, совместимость
  с `cargo binstall`.
- **A3. Component pack**: подписанный архив на компонент — исходники, полное
  vendor-дерево, `manifest.json` (`pack_format`, `light_compat`, `features`,
  `tags`, хеши крейтов); генерация в релизном CI.
- **A4. Локальный склад**: content-addressed store
  (`%LOCALAPPDATA%\light\store`, `LIGHT_STORE`), атомарная распаковка,
  `light store list|verify|clean|path`, пропуск уже установленного.
- **A5. Интеграция**: `add`/`init`/`build`/`search` — сначала pack, потом
  crates.io; единый загрузчик (тайм-ауты, 3 повтора с resume, проверка
  sha256), `--offline`/`--online`.
- **A6. `light.lock`**: версии и sha256 крейтов, хеш/подпись пака, версия
  формата; `light check`/`light doctor` сверяют lock, склад и `Cargo.lock`.
- **A7. Наблюдаемость**: в логах — источник, байты, пропущенные крейты,
  время этапов, результат проверки подписи.

**B. Исправления BUG-01…BUG-13 (из матрицы 0.23.0) и BUG-14 (найден при
релизе 0.24.0)** (каждый — с регрессионным тестом).

- **S1**: BUG-01 (шаблон `todo`/строковый `v-model` без фич форм: гейтить
  генерацию `NodeKind::Radio`/`Select` в макросе + понятная диагностика),
  BUG-09 (`list` в реестре; сверка реестра с метаданными компонентов в CI).
- **S1.7**: закрытие BUG-01 и BUG-09 регрессионными тестами:
  - BUG-01 — `light-fw/tests/vmodel_no_form_features.rs` (гейт `elements-basic`,
    `#[template]` с `<text v-model>` компилируется без фич форм).
  - BUG-09 — `light-cli-core/tests/templates_build.rs` (6 вариантов `light init`
    компилируются offline) + `light/tests/cli.rs` (e2e `light dev` с `<list>`:
    позитивный build/ready и негативный available/hint без `--yes`).
- **S2**: BUG-02 (`search --yes` 404 — единый загрузчик), BUG-08 (`--detach`
  рапортует успех до warm-up build) — **закрыто в 0.25.0 (S1.5–S1.6)**,
  BUG-10 (optional-зависимости не видны проверке тегов → повторная
  автоустановка), BUG-11 (`--agent` не создаёт session recorder) — **закрыто в
  0.25.0 (S1.5–S1.6)**.
- **S3**: BUG-03 (runtime-парсер: `v-else`/`v-else-if`, info вместо
  stderr-ошибки), BUG-04 (атрибуты валидации в `tree`/`state`/`find`),
  BUG-05 (`SELECT`/`set-state` в CLI, опции `<select>` в дереве), BUG-06
  (`FOCUS`/`--window`/`windows`), BUG-07 (кэш инстансов `CustomElement`),
  BUG-12 (handshake пэра DevTools), BUG-13 (`--stop` по sidecar, не по порту) —
  **закрыто в 0.25.0 (S1.5–S1.6)**.
- **BUG-14 (найден при релизе 0.24.0)**: `light publish` при недоступности
  crates.io API откатывается на repo-wide git-тег `v<version>` и считает все
  крейты уже опубликованными (в 0.24.0 так пропущены `light-fw`,
  `light-fw-ui`, `light-fw-icons` → опубликованы вручную через `--only`).
  Fallback не должен трактовать общий тег как признак публикации каждого
  крейта; нужен регресс-тест `API Unavailable + тег vX.Y.Z → not published`.

**C. DX для человека**: прогресс и фазы сборки (C1); `--yes`/`--no` и
`LIGHT_NONINTERACTIVE` без зависаний в non-TTY (C2); синхронизация
CLI ↔ help ↔ README ↔ `AGENTS.md` (C3); ошибки формата «что → почему → что
сделать» (C4); реестр из метаданных с `features`/`tags`/`compat` (C5);
«золотой путь» после `init` (C6); UTF-8/`NO_COLOR`/`--json`/коды возврата
(C7).

**D. DX для AI-агента**: единый контракт `dev --detach --agent --json`
(`ok`, `app_pid`, `build_status`, `session_dir`, `log_path`),
`dev --status --json`, `--wait-ready`, идемпотентный `--stop` (D1);
CLI-паритет DevTools — `set-state`, `select`, `focus`, `windows`, `wait`,
расширенные `find` (D2); полный снимок `tree`/`state` (валидация, опции,
окна, значения виджетов, метрики, a11y) (D3); `capabilities --json`,
handshake с версией протокола, стабильные коды и `error.code` (D4);
`AGENTS.md` из единого источника с рецептами и таблицей «симптом → команда»
(D5).

**E. Документация и миграция**: установка одним файлом (основной путь),
паки/склад/офлайн, `cargo install` как fallback; миграция проектов на паки
и откат на crates.io; изменения контрактов — в CHANGELOG/release notes.

**F. Тесты и CI**: регресс на каждый пункт B–D, синхронизация реестра и
`--help`/`AGENTS.md`, e2e поставки (обрыв/тайм-аут/подмена пака, повторный
`add` — 0 сетевых запросов, офлайн-сборка), повторный прогон «Путь нового
пользователя» с закрытием 9 прежних PARTIAL.

**Этапы (порядок работ):**

1. **Стабильность** — BUG-01, BUG-09, BUG-02, BUG-08, BUG-10, BUG-11,
   BUG-14; C2, C3, частично C4.
2. **Агентный контур и DX** — BUG-03…BUG-07, BUG-12, BUG-13; C1, C4–C7;
   D1–D5.
3. **Поставка** — A1–A7, E.
4. **Стабилизация и приёмка** — CI-матрица, регресс, повторный прогон,
   закрытие PARTIAL.

*Зависимости: BUG-02 и BUG-09/BUG-10 используют общий загрузчик/реестр из
этапа 3 — проектируются вместе, но исправления этапа 1 не ждут паков.*

**Критерии приёмки (кратко):** базовый CLI ≤ 60 крейтов; установка на чистую
Windows x64 одним файлом ≤ 30 с без Rust/Cargo с проверкой подписи; паки и
склад работают, повторный `add` — 0 сетевых запросов, подмена в складе
обнаруживается; офлайн-сборка по `light.lock` воспроизводима; все 13 багов
матрицы и BUG-14 закрыты с тестами; «золотой путь» агента выполняется только
штатными командами CLI; help/README/`AGENTS.md` синхронизированы; повторный прогон
матрицы — без FAIL и необъяснимых PARTIAL.

**Риски:** SmartScreen/Gatekeeper без подписи кода (мера — SHA256/подпись и
документация); размер релизных ассетов (zstd, деление по компонентам,
зеркало); несовместимость пака ( `light_compat` + fallback на crates.io);
ошибки собственного загрузчика (watchdog, атомарность, тесты на обрыв);
объём релиза (must-have — баги и критерии, nice-to-have — `batch`,
`click --xy`).

---

## Версия 0.26.0 — Агентный цикл (запланировано)

*Основание: rc-приёмка 0.25.0 — 3 чистых прогона × 48 фич (run-1: PASS 17 /
трение 24 / FAIL 0; run-2: PASS 22 / трение 14 / FAIL 0; run-3: PASS 20 /
трение 26 / FAIL 0), точечная перепроверка 0.25.0-rc.2 (R1–R5 PASS), черновик
«План доработки агентского взаимодействия Light 0.25» (этап 4) и пожелания
тестеров (`issues.md`/`wishes.md` прогонов).*

*Цель: сократить оставшееся трение на всём цикле агента — развёртывание →
инициализация → подбор и установка компонентов → разработка и DevTools →
сборка/диагностика → публикация, — чтобы агент проходил цикл по
сгенерированному `AGENTS.md`, `--help`, ошибкам и `--json`, не читая исходники
фреймворка.*

**A. Развёртывание и окружение.**

- **A1. Установка одним файлом**: `install.ps1`/`install.sh` в релизных
  ассетах (сейчас — только raw URL с тегом); зеркала/офлайн-установка;
  предполётные проверки предпосылок (`ssh-keygen`, Python для `install.sh`,
  права записи) с ошибкой «что → почему → что сделать».
- **A2. Release smoke для установки**: CI-проверка `install.ps1` на Windows
  runner с чистым `PATH` без OpenSSH; сверка состава ассетов с
  `light-release.json`/`SHA256SUMS` в обе стороны (нет лишних/недостающих).
- **A3. Диагностика окружения**: `light doctor` проверяет `rustc`/`cargo`,
  `cargo-clippy`/`rustfmt` (нужны `light publish`), `ssh-keygen`, доступ к
  registry и выдаёт машинно-читаемый отчёт (`--json`) с рекомендациями.

**B. Онбординг и `light init`.**

- **B1. `light init` без TTY**: однозначное поведение без ожидания ввода и
  явная подсказка; принять и зафиксировать решение по `--yes` (не добавлять
  или добавить аддитивно) в `AGENTS.md`/quickstart/help.
- **B2. Полные рецепты в `AGENTS.md`/guide**: не указатели, а готовые
  фрагменты для `show_toast`/`<toast-container>`, `<tooltip>`, `<dialog>`,
  `<progress :value>`, `TableHandle`/`ListHandle`/`TextRow`, `spawn` +
  `post_update`, multi-window/shared state, a11y (`role`/`aria-*`/`announce`),
  `<image>`/file-dialog; таблица «симптом → команда»; проверка примеров
  компиляцией в CI.
- **B3. Синхронизация `AGENTS.md` и сайта документации**: `--update-agents`
  показывает diff/проверяет устаревание; post-release smoke проверяет
  развёрнутую версию guide (после 0.25.0-rc.2 сайт отставал от релиза).

**C. Компоненты, метаданные и реестр.**

- **C1. `provides.elements` без ручного шага**: `light add` дописывает теги
  плагина/виджета в `[package.metadata.light.provides].elements` потребителя
  (или `#[template]` резолвит `[package.metadata.light]` из `path`--зависимостей
  и `Cargo.lock`) — убрать расхождение «`light check` видит пакет, а сборка
  падает на «неизвестный элемент»».
- **C2. `light check` и сборка согласованы**: неизвестный тег — ошибка по
  умолчанию (или явная подсказка `--strict` в выводе `init`/`dev`/`build`);
  ошибка макроса `#[template]` предлагает конкретные `light add` и строку
  `provides.elements`.
- **C3. `light add`**: различать `--feature` (фича `light-fw`) и `--features`
  (фича крейта) в help и ошибках; печатать `feature_hints` и в текстовом
  выводе (не только `--json`); понятная ошибка при неверной фиче; имена
  авто-фич (`ui` vs `widget-*`) — согласовать и подсказать.
- **C4. `light add --offline`**: не смешивать offline-резолв и non-TTY
  подтверждение — либо понятная ошибка с подсказкой `--online`/`vendor/`, либо
  подтверждение с `--yes` до разрешения.
- **C5. Склад и паки**: `light store` уважает `CARGO_HOME`/`--store` (для
  изолированных прогонов); `light pack build --help` — единый пример
  `keygen → build → inspect`; локальный `pack`/`store`/offline-сценарий в
  guide.
- **C6. Runtime/compile-паритет**: динамические атрибуты (`:value`, …) на
  кастомных элементах/виджетах в runtime-шаблоне — поддержать или давать
  однократную явную диагностику вместо «немого» отката на static.
- **C7. Layout-края**: воспроизвести unit-зондом и исправить (или явно
  задокументировать) `h=0` у верхнеуровневого текста и нулевую ширину
  `checkbox`/`radio` в горизонтальном ряду.

**D. DevTools и единый агентный протокол.**

- **D1. `--json` для всех команд**: `init`, `add`, `remove`, `update`,
  `check`, `doctor`, `lock`, `store`, `pack`, `vendor`, `publish` — единая
  схема `{"ok":…}`/`error.code`, единые exit-коды; `--dry-run` для всех
  изменяющих команд; `capabilities --json` перечисляет команды/флаги/коды
  ошибок/версии JSON-схем.
- **D2. Паритет справки DevTools**: `light devtools --help` и
  `light devtools help` перечисляют одни и те же команды, коды ошибок и
  примеры (сейчас коды — только в `help`).
- **D3. Ошибки `find`/протокола**: структурированный ответ сервера на
  отсутствие совпадения вместо строки `null`; CLI-маппинг в `error.code`
  (в 0.25.0 — `devtools_not_found`); `--within`/AND-фильтры в `help`.
- **D4. `light dev --detach`**: причина первого `app_failed` в JSON/логе и
  подсказка повторить; явная семантика `--timeout` (warm-up + handshake).
- **D5. Ключи DevTools**: поддержать позиционные ключи для `type`/`click`/
  `move` (безопасный авто-выбор) или оставить подсказку handler/literal key —
  согласованно в CLI и docs.
- **D6. Снимки и метрики**: единые имена полей (`idle_ms`/`frame_ms`),
  полнота `select`/`widgets`/`a11y` в `tree`/`state`; стабильные схемы
  session recorder.

**E. Сборка, диагностика и публикация.**

- **E1. Диагностика сборки**: ошибки `light build`/`dev` в формате
  «что → почему → что сделать» с машинным кодом; отсутствие
  `cargo`/`rustc`/MSVC — понятная ссылка на установку toolchain.
- **E2. `light publish --dry-run`**: проверять предпосылки (`clippy`,
  `rustfmt`, сеть, токен) до тяжёлых гейтов; сообщать о missing tools как о
  проблеме окружения; `--json` и предсказуемые коды возврата.
- **E3. `light publish`**: машинно-читаемый отчёт по крейтам (17/17,
  идемпотентность, проверка API) и `--json`.

**F. Документация, API-доки и тесты.**

- **F1. Rustdoc с примерами**: `TableHandle`/`ListHandle`, `show_toast`,
  `#[component]`/`CustomElement`, `spawn`/`post_update` — чтобы docs.rs
  закрывал то, что не попало в guide; примеры компилируются в CI.
- **F2. Регресс и приёмка**: на каждый пункт — тест, падающий без фикса
  (включая `provides`-резолв, layout-края, JSON-контракты); 3 чистых прогона
  «Путь нового пользователя» (48 фич) на артефактах 0.26; синхронизация
  снапшотов `AGENTS.md`/`--help`/registry.

**Этапы (порядок работ):**

1. **Метаданные и сборка** — C1, C2, C4, C7, E1.
2. **Агентный протокол и DevTools** — D1–D6, C3, C5.
3. **Развёртывание и публикация** — A1–A3, E2, E3.
4. **Документация, API-доки и приёмка** — B1–B3, C6, F1, F2.

**Критерии приёмки (кратко):** чистая Windows: Rust + Light ставятся из
релизных ассетов без ручных обходов (включая PATH без OpenSSH), подпись и
идемпотентность проверяются; fresh `light init` + `light add` виджетов
собирается без ручного `provides` и `light check --strict` = 0; агент проходит
цикл deploy → init → add → dev/DevTools → build → publish dry-run только по
`AGENTS.md`/`--help`/JSON; все изменяющие команды поддерживают `--json`,
`--dry-run` и стабильные коды; `devtools --help` = `devtools help`; 3 прогона
× 48 — FAIL 0, BLOCKED/LIMITATION только с доказательствами; docs/rustdoc
синхронны, CI зелёный.

**Риски:** расширение `--json`/кодов — публичный контракт (нужна фиксация
схем и совместимость); авто-`provides` меняет `Cargo.toml` потребителя
(идемпотентность, форматирование, workspace); runtime-поддержка кастомных
`:value` — горячий путь и регрессии; layout-фиксы — визуальные регрессии
(нужны pixel/layout-зонды); поддержание rustdoc/примеров в актуальном
состоянии.

---

## Не в плане

- Замена Rust на другой язык.
- Свой менеджер пакетов вместо Cargo.
- Свой реестр вместо crates.io.