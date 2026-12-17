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
- **Кросс-компиляция**: CI-матрицы для сборки под Linux/Windows/macOS из любой ОС.
- **Каталог компонентов**: развитие `light search` и `light check`.
- **Фиче-зависимые подсказки реестра (`table`/`list` в `registry.toml`)**:
  добавить в записи реестра поле `features` и учитывать его в `light check`/
  `light add`/`light search`; для `light-fw-ui` указать `widget-table`/
  `widget-list` (сейчас они не входят в `default`, поэтому `table`/`list`
  намеренно не перечислены в `registry.toml`, а `<list>` без `light-fw-ui`
  не получает подсказку; `<table>` при этом уже в `STANDARD_TAGS`). Заодно
  синхронизировать `registry.toml` с `[package.metadata.light.provides]`
  в `light-fw-ui/Cargo.toml`, где `table`/`list` уже перечислены для
  макроса `#[template]`.

---

## Не в плане

- Замена Rust на другой язык.
- Свой менеджер пакетов вместо Cargo.
- Свой реестр вместо crates.io.