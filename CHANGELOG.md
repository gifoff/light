# Changelog

Все заметные изменения проекта. Формат основан на [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/), версии — по [Semantic Versioning](https://semver.org/lang/ru/).

## [Unreleased] — 0.25.0

### Fixed

- RC-приёмка (rc.2): `light devtools find` без совпадений — exit 1 и ошибка
  `devtools_not_found` (ранее `null` с кодом 0), ошибки сервера `find`
  (`unknown window`/таймаут/некорректный ответ) — exit 1; подтверждения
  `add`/`remove`/`search`/`update`/`publish` в non-TTY подсказывают `--yes`;
  `light remove` удаляет фичи, опустевшие после внешнего `cargo remove`.
- PR #64 (beta): `light lock` резолвит точные версии из `Cargo.lock` и
  игнорирует внутренние крейты фреймворка (не компоненты); `install.ps1`
  находит Windows OpenSSH `ssh-keygen` в `System32\OpenSSH` (без unsigned
  fallback); release assets — без сырого `light`.
- PR #65 (rc): online `light search` сливает совпадений встроенного реестра
  (фолбэк при сетевой ошибке; pre-release встроенных — только с `--pre` или
  для pre-release ядра); `light add` автоматически разрешает pre-release для
  pre-release ядра и выбирает фичу `ui`-типа; DevTools `ok:false`/
  неизвестный ключ/нет обработчика/таймаут — exit 1 (JSON `error.code`),
  `type` — подсказка handler/literal keys, `find` — AND фильтров;
  `light check` разрешает метаданные `path`-плагина, `required`/
  `:validator`/`@validate` учитывают валидацию, `<option label="...">`
  поддерживается; `--timeout` — жёсткая верхняя граница `dev --detach`.
- BUG-10: optional-зависимости компонентов теперь видны `light check`/`dev`/`light add`
  (используется `cargo metadata --all-features` + синтез из манифеста/реестра).
- `light add` теперь гарантирует, что добавленная feature достижима из `[features].default`;
  `light remove` очищает висячие ссылки на удалённые feature.
- BUG-08: `light dev --detach` ждёт warm-up build и готовности приложения (DevTools handshake)
  до печати JSON; новый флаг `--timeout <SEC>` (дефолт 120 с); на Windows дочерний процесс
  не наследует пайпы stdout/stderr (нет hangs/потери выхода).
- BUG-11: `--agent` сессия создаётся до spawn и финализируется по всем путям (guard Drop,
  detach-провал, внешний kill через sidecar, `stop`, `devtools session stop`); сессия не
  остаётся без `summary.md` и с маркером `current`. При `--detach --agent` предыдущая активная
  сессия финализируется (`summary.md`) при замене.
- BUG-13: `light dev --stop` работает по sidecar + lock, а не по порту; чужой листенер на 9229
  больше не возвращает `ForeignPort` (exit 1) — теперь `NoInstance` (exit 0), чужой процесс не
  убивается; защита от PID-reuse.
- BUG-01: `v-model` без фич форм (гейт `NodeKind::Radio`/`Select` в макрос).
- BUG-09: `<list>` в реестре (сверка с метаданными компонентов); регрессионные
  тесты `light-fw/tests/vmodel_no_form_features.rs`,
  `light-cli-core/tests/templates_build.rs`, e2e `light dev` с `<list>`.
- S4.2: фикс фокуса DevTools (`light devtools focus` + persistent active token).

### Added

- C2: явная политика auto-install: флаги `--yes`/`--no` (алиас `--no-auto-install`) для
  `light build`/`light dev`; переменная окружения `LIGHT_NONINTERACTIVE`; TTY-промпт
  с тайм-аутом 30 сек; non-TTY без `--yes` → exit 1 со списком и подсказкой
  (без чтения stdin и сети).
- `--timeout <SEC>` для `light dev --detach`: длительность ожидания warm-up build и готовности
  приложения (диапазон 1..=3600, дефолт 120 с); не передаётся в cargo.
- Расширены JSON `light dev --detach` (успех и провал): `log`/`log_path` (project-relative, `/`),
  `app_pid`, `supervisor_pid`, `phase`, `build_status`, `app_ready`, `session_dir`.
- `light dev --status`/`--wait-ready`/`--no-session`/`--json`/`--quiet`; `light build
  --json`/`--quiet` (`BuildReport`); `light init --update-agents`, `--offline`/`--online`;
  `light update --all`/`-y`/`--dry-run`/`--no-verify`; `light lock --check`/`--json` (v2);
  `light capabilities [--json]`.
- DevTools: `windows`/`focus`/`select`/`set-state`/`wait`/`help`, `--window <id>`,
  `find --role`/`--key`/`--within`, `key --named` (12 именованных клавиш);
  снимок: `schema_version`, `windows`, `a11y`-журналы, `widgets`, `layout`;
  `tree` — `attrs` объектом и `select` (`value`/`disabled`/`options`).
- Runtime: цепочки `v-if`/`v-else-if`/`v-else`; однократные диагностики
  неподдерживаемых директив (`v-for` — откат на static); кэш `CustomElement`
  между кадрами по `окно + ключ + тег`.
- `light pack keygen`/`build`/`inspect` (Ed25519, детерминированные `.lightpack`),
  `light store` (`path`/`list`/`verify`/`clean`); `pack inspect` — верхнеуровневые
  `signature_verified`/`checksums_verified`/`compatible`; обнаружение крейтов с
  `version.workspace = true`; компонентные пакеты и индекс `components-<version>.json`
  в `release.yml` (8 таргетов, `package-components.ps1` перед `make-release-manifest.ps1`).
- Загрузчик `.crate`: URL `{download_url}/crates/<name>/<name>-<version>.crate`,
  sha256 по API, повторные попытки (до 3, 500 мс), таймаут 30 с; Range-resume
  не реализован.

### Breaking

- Non-TTY без `--yes`: раньше компоненты устанавливались автоматически, теперь —
  exit 1 со списком и инструкцией `light add`.
  **Миграция:** добавьте `--yes` в CI/агентские скрипты для сохранения прежнего
  поведения.
- `light dev --detach` JSON/lifecycle: ждёт warm-up build и готовности; при
  провале — `{"ok":false,…}` (exit 1) с фактическим `build_status`/`phase`;
  `--stop` при чужом процессе на 9229 — exit 0 (`NoInstance`).
- SNAPSHOT: `layout` теперь заполняется (было `null` при отсутствии раскладки);
  добавлены `schema_version`/`windows`/`a11y`/`widgets` — старые снимки
  разбираются как `schema_version: 0`.

### Changed

- Пререлизный поток 0.25.0: `alpha` → `beta` → `rc` (`X.Y.Z-alpha.N`/
  `-beta.N`/`-rc.N`) через `install.ps1 -Version …` и crates.io-публикацию
  на каждой стадии (по решению мейнтейнеров); release assets — без
  сырого `light`.
- `light dev --stop` больше не возвращает ошибку при чужом процессе на 9229 (exit 0 / `NoInstance`);
  финализирует активную agent-сессию (`summary.md`).
- `light dev --detach` при провале сборки/готовности теперь печатает `{"ok":false,…}` (exit 1)
  с фактическим `build_status`/`phase` из sidecar-снимка.

## [0.24.0] - 2026-12-22

### Added

- **Статические выражения в шаблонах (0.24.0, S1)**: в интерполяциях
  `{{ … }}`, условиях `v-if`/`v-else-if` и динамических атрибутах `:attr`
  (включая атрибуты кастомных элементов) поддерживаются литералы, пути и
  цепочки полей, `!`/`-`, арифметика, сравнения, `&&`/`||`, скобки, вызовы
  методов (`quantity(count)` → `self.quantity(...)`) и ленивый тернарник
  `a ? b : c` (только верхний уровень). `null`: в тексте — пустая строка,
  в `:attr` — атрибут не задаётся, в `v-if`/`v-else-if` и ветках тернарника —
  ошибка компиляции. В `runtime-templates` шаблон с выражениями откатывается
  на статическое дерево.
- **Runtime-интерпретатор выражений (0.24.0, S2)**: в `runtime-templates`
  выражения `{{ … }}`, `v-if`/`v-else-if` и `:attr` кастомных элементов
  вычисляются на лету: литералы (`null`/`true`/`false`, числа, строки),
  пути, арифметика (checked, деление на ноль — ошибка), сравнения, `!`/`-`,
  `&&`/`||` с short-circuit, скобки, тернарник. Ошибка оценки или вызов
  метода → `warn!` и откат на статическое дерево; `null` в `v-if` — откат,
  в `:attr` — атрибут отбрасывается.
- **T17 — настоящий semver и `--pre` (0.24.0, S3)**: проверка совместимости
  ядра переведена на `semver::VersionReq`/`semver::Version` (настоящая
  caret-семантика `^0.23` = `>=0.23.0,<0.24.0`); `#[component]` генерирует
  требование `^<версия light-fw-macros>`; `registry.toml`, фабрики и тестовые
  фикстуры обновляются по версии пакета. У `light search` и `light add`
  появился флаг `--pre` (по умолчанию только stable; явный `--version` имеет
  приоритет; yanked-версии исключаются); в JSON `light search` добавлено поле
  `"pre": bool`.
- **Feature-aware реестр и CLI (0.24.0, S4)**: в записях `registry.toml`
  добавлена карта `features` («Cargo-фича → элементы», ключ `default` —
  элементы при включённых default-фичах).
  - `light check`: элемент, выключенный фичами зависимости (`<list>` без
    `widget-list`, `<progress>` при `default-features = false`), попадает в
    `available` с подсказкой `light add <crate> --features <feature>`, а не в
    `unknown`; в JSON `available[]` добавлены `feature` и `command`.
  - `light add`: автоматически добавляет недостающие фичи крейта по
    использованным в шаблонах тегам (`<list>` → `widget-list`), сохраняет
    явные `--features`; для уже установленного компонента дописывает
    недостающие фичи в существующую зависимость (без перезаписи `light.lock`).
  - `light search`: колонка `FEATURES` с подсказками из встроенного реестра;
    в JSON `results[]` добавлено `feature_hints: [{feature, elements, command}]`.
- **Кросс-компиляционная CI-матрица (0.24.0, S5)**: job `cross-check`
  (`fail-fast: false`, `max-parallel: 1`) проверяет compile-check под
  `ubuntu-latest` (`x86_64-unknown-linux-gnu`, `x86_64-unknown-linux-musl`,
  `aarch64-unknown-linux-gnu`), `macos-latest` (`aarch64-apple-darwin`,
  `x86_64-apple-darwin`), а также cross-clippy `light-fw-cli-core` и
  `light-gui` под Linux с `windows-latest`.

### Changed

- `light check` больше не требует компонент для стандартных тегов ядра
  (`<table>`, `<dialog>` и др.) после синхронизации `registry.toml` с
  `light-fw-ui`.
- `light add` для уже установленного компонента с недостающей фичей обновляет
  `Cargo.toml` (строковая/табличная/`workspace`/`path`/`optional` формы
  сохраняются) и проверяет сборку через `cargo check`; `--dry-run` диск не
  меняет.
- `light search` без `--pre` показывает только stable-версии; с `--pre` —
  также pre-release.
- `#[component]` и тестовые фабрики сверяют требование ядра с версией
  пакета, а не с захардкоженным `^0.23`.

### Fixed

- `dispatch_vmodel` в `light-fw-macros` генерирует обращения к
  `NodeKind::Checkbox`/`Radio`/`Select` только при включённых
  соответствующих фичах — `example-data-table` снова собирается на
  `release/0.24.0` без `--all-features`.
- Runtime-шаблоны с выражениями в `v-if` и динамических атрибутах больше не
  теряют значения: выражения вычисляются интерпретатором, при ошибке —
  статический фолбэк.
- `resolve::needed_components` пропускает стандартные теги до поиска в
  реестре: `<table>`/`<dialog>` не требуют `light-fw-ui`; `<list>` требует.

### Breaking

- `light_fw_cli_core::registry::ComponentInfo` получил публичное поле
  `features: BTreeMap<String, Vec<String>>` — конструирование структуры
  литералом требует нового поля (чтение реестра через `ComponentRegistry`
  не ломается; у старых реестров без `features` карта пустая).
- В JSON `light search`/`light check` изменения только аддитивные; текстовый
  вывод `light check` для элементов с фичами дополнен подсказкой.

### Ограничения

- **Данные (`<table>`/`<list>`, v1):** ячейки таблиц и элементы списков —
  только текст (`Vec<String>`); `source` уникален в пределах UI-потока;
  при смене фильтра скролл клампится, а не сбрасывается в начало; фичи
  `widget-table`/`widget-list` не входят в default-набор `light-fw-ui`.
- **UI/CLI (с 0.22.0):** `select` нельзя переключить через DevTools;
  `aria-label` на кастомных элементах теряется;
  `<tooltip>`/`<dialog>`/`<progress>`/`<toast-container>` игнорируют
  `pointer-events`; `<progress>` игнорирует `width`; невалидные `size`/`color`
  у `<icon>` молча игнорируются.
- **Кросс-компиляция (0.24.0, S5):** только compile-check под неродные triple’ы,
  без линковки/запуска бинарников; Windows-строка матрицы проверяет
  `light-fw-cli-core` и `light-gui` (полный workspace check на Windows-хосте
  требует `x86_64-linux-gnu-gcc` для C-кода `ring`).

## [0.23.0] - 2026-12-17

### Added

- **`@scroll` и `Event::Scroll` (0.23.0, фаза A)**: контейнер с
  `overflow="auto"`/`"scroll"` доставляет `Event::Scroll(ScrollInfo)` —
  `x`/`y` (текущее смещение) и `max_x`/`max_y` (предел прокрутки) —
  обработчику `fn(&self, info: ScrollInfo)`. Работает в static- и
  runtime-шаблонах; без явного `key` ключ узла в runtime — имя обработчика
  (в приоритете после `@keyup`). Событие идёт от прокручиваемого узла к
  родителям; `Scroll` не вызывает `@click`; на границе прокрутки (смещение
  не изменилось) событие не отправляется.
- **`EventCtx::target` (0.23.0)**: плагин в `on_event` видит в
  `ctx.target` ключ узла, получившего событие; если событие пришло изнутри
  кастомного элемента, это самый глубокий узел hit-стека, а не обязательно
  корень плагина.
- **`light devtools wheel` (0.23.0)**: `light devtools wheel --key <key>
  [--dx N] [--dy N]` прокручивает узел (или ближайший прокручиваемый предок)
  и доставляет `Event::Scroll`; положительные дельты — вниз/вправо, на
  границе клампа ответ `ok` без события. В протоколе DevTools —
  `WHEEL <key> <dx> <dy>`.
- **`<table>` (0.23.0, фаза B)**: кастомный виджет `light-fw-ui` (фича
  `widget-table`, не включён по умолчанию): виртуализированный скроллер,
  режимы `virtual` / `pages` / `infinite`, заголовок, 12-колонковая сетка
  (`column-spans`), слоты (`slot="header"` / `slot="footer"`),
  `pagination`, пустое состояние, встроенная тема; данные —
  `TableHandle` (thread-local реестр по `source`), колбэки
  `on_row_click` / `on_load_more` / `on_sort` / `on_page`.
- **`<list>` (0.23.0, фаза B)**: кастомный виджет `light-fw-ui` (фича
  `widget-list`, не включён по умолчанию): виртуализированный скроллер,
  пустое состояние, встроенная тема; данные — `ListHandle` (thread-local
  реестр по `source`), колбэк `on_load_more`.
- **12-колонковая сетка `<table>` (0.23.0)**: атрибут
  `column-spans="2,4,4,2"` — веса колонок (нормализуются суммой); заголовок
  и строки выстроены по одной сетке, ширина колонки пропорциональна весу.
- **Слоты `<table>` (0.23.0)**: прямые дети с `slot="header"` /
  `slot="footer"` попадают в заголовок (до header-row) и футер; дети без
  слота и с неизвестным слотом не рендерятся.
- **`pagination` у `<table>` (0.23.0)**: `header` / `footer` (дефолт) /
  `none`; неизвестные значения — дефолт `footer`.
- **Встроенная тема `<table>`/`<list>` (0.23.0)**: цвета, высоты и отступы
  фиксированы в крейте `light-fw-ui`; переопределение темы из разметки пока
  не поддерживается.
- **Метрики производительности в DevTools (0.23.0, фаза C)**: `SNAPSHOT` теперь
  содержит поле `metrics` (опциональное, аддитивное): `fps` (кадры за 1 с),
  `idle_ms` (мс с последнего кадра), `frame_ms`, `diff_ms`, `layout_ms`,
  `click_ms`, `click_to_frame_ms` (count/last/avg/max) и общий `count`.
  Длительности записываются с дробной частью в миллисекундах.
  Доступны через CLI `light devtools state` и Web UI; требуют фичу `devtools`
  (входит в `light-fw/dev-mode`, т.е. в `light dev`).
- **Панель метрик в Web UI DevTools (0.23.0, фаза C)**: отдельная панель между
  State и журналом событий показывает fps, frame, diff, layout, click,
  click-to-frame, idle и «кадров: N · кликов: M».

### Changed

- **Порядок доставки событий плагинам (0.23.0)**: кастомный элемент получает
  событие на своей позиции в hit-стеке — более глубокие узлы обрабатывают
  его раньше, а сам элемент останавливает дальнейшую доставку (поведение
  0.22.0, восстановленное после регрессии фазы A).

### Fixed

- **Ключи children кастомных элементов в runtime-режиме (0.23.0)**: дети
  кастомных элементов в runtime-дереве теперь получают ключи, производные
  от ключа элемента (`<key элемента>.<i>`), а не корневые `.0`/`.1`;
  коллизии ключей slot-детей устранены, адресация DevTools по имени
  обработчика работает.
- **DevTools и вложенные ключи плагинов (0.23.0)**: события DevTools
  (`click`, `dblclick`, `mouse-down`/`mouse-up`, `move`/`move-leave`,
  `mouse-move`), адресованные ключу внутри кастомного элемента,
  доставляются ближайшему плагину-предку (раньше — только точное совпадение
  ключа).
- **Read-only команды DevTools больше не вызывают перерисовку (0.23.0, фаза C)**:
  `TREE`, `LAYOUT`, `FIND`, `SAVE_STATE`, `SAVE_ALL` и `SHUTDOWN` не запрашивают
  redraw; в простое приложение не держит redraw-цикл (≈2 fps → 0), что искажало
  метрики производительности.
- **Точность метрик производительности (0.23.0, фаза C)**: `frame_ms`/`diff_ms`/
  `layout_ms`/`click_ms`/`click_to_frame_ms`/`idle_ms` теперь измеряются с
  дробной частью в миллисекундах (раньше — целые, длительности < 1 мс терялись);
  `click_to_frame_ms` считается от начала клика до `present()` следующего кадра.
- **Пример `data-table`: статус-бар теперь виден (0.23.0, фаза C)**: высота окна
  увеличена (1200 → 1260), чтобы строка `selected / clicks / page / …`
  не обрезалась.

### Breaking

- `vdom::Event` получил вариант `Scroll(ScrollInfo)`: исчерпывающий `match`
  по `Event` без ветки `Scroll` перестанет компилироваться.
- `plugins::EventCtx` получил публичное поле `target: String` (ключ узла,
  получившего событие): конструирование структуры литералом требует нового
  поля, используйте `EventCtx::new`/`EventCtx::with_target`.

### Ограничения

- **Данные (`<table>`/`<list>`, v1):** ячейки таблиц и элементы списков — только
  текст (`Vec<String>`); `source` уникален в пределах UI-потока (в multi-window —
  разные id); при смене фильтра скролл клампится, а не сбрасывается в начало;
  фичи `widget-table`/`widget-list` не входят в default-набор `light-fw-ui`.
- **UI/CLI (с 0.22.0):** `select` нельзя переключить через DevTools;
  `aria-label` на кастомных элементах теряется;
  `<tooltip>`/`<dialog>`/`<progress>`/`<toast-container>` игнорируют
  `pointer-events`; `<progress>` игнорирует `width`; невалидные `size`/`color`
  у `<icon>` молча игнорируются.

## [0.22.0] - 2026-12-12

### Added

- **`light-fw-css` (0.22.0, фаза 1)**: новый крейт — токенайзер, парсер
  селекторов и деклараций (38 свойств, `!important`, комментарии),
  `StylePatch`, специфичность селекторов и восстановление после ошибок
  (`ParseOutcome`). Без зависимости от `light-vdom`.
- **Матчинг селекторов и каскад `light-fw-css` (0.22.0, фаза 2)**:
  `ElementView`, `Selector::matches` (потомки/дети, backtracking,
  линейное время), `cascade` и `cascade_patch`; `!important` и
  специфичность учитываются, ошибки применения собираются в `Vec`.
- **Каскад CSS в шаблонах (0.22.0, фаза 2)**: `<style>` и
  `<link rel="stylesheet">` разбираются на этапе компиляции и применяются
  к стилям VDOM-узлов. Приоритет: значения по умолчанию → CSS →
  инлайн-атрибуты Light. Поддерживаются `tag`/`.class`/`#id`, `*`,
  составные селекторы, списки через запятую, потомки (` `) и дети (`>`),
  `!important` и специфичность. Динамические `:id`/`:class` исключают
  элемент из статического матчинга. `<link>` — void-элемент (`/>`
  не обязателен). Runtime-каскад и hot-reload `.css` — см. ниже.
- **Каскад CSS в runtime-шаблонах (0.22.0, фазы 2–3)**: `<style>` и
  `<link rel="stylesheet">` собираются в единый `Stylesheet` при чтении
  шаблона с диска; матчинг и каскад применяются к VDOM-узлам так же, как в
  compile-time. Ошибка CSS в runtime не роняет окно: однократное
  предупреждение и статическое дерево из бинарника.
- **Hot-reload зависимостей шаблона (0.22.0)**: watcher рекурсивно обходит
  `src/` и `templates/`; `.html`, `.css` и `.png` шлют `RELOAD_TEMPLATE`
  без пересборки. Runtime-парсер отслеживает mtime самого шаблона, всех
  вложенных `<include>` и подключённых `.css` — правка любого из них
  перерисовывает окно.
- **`<include>` в runtime-шаблонах (0.22.0)**: включаемый файл вставляется на
  место тега (позиционные ключи совпадают со статическим деревом), путь —
  относительно включающего файла; циклы и отсутствующие файлы дают ошибку
  без panic.
- **Один экземпляр `light dev` (0.22.0)**: при старте предыдущий экземпляр
  останавливается (Light определяется по протоколу DevTools `PING` → `PONG`,
  а не по открытости порта), последний запуск выигрывает; работает и для
  экземпляра из другого проекта. Порты фиксированы: DevTools
  `127.0.0.1:9229`, Web UI `127.0.0.1:9228`. Чужой процесс не убивается:
  код 1 с PID; если приложение не заняло DevTools — код 2.
- **`light dev --stop` (0.22.0)**: останавливает supervisor и приложение,
  освобождает порты 9228/9229; идемпотентен (код 0, если экземпляра нет).
  `light devtools session stop` также останавливает экземпляр (best-effort).
- **`SHUTDOWN` (DevTools, 0.22.0)**: graceful-завершение приложения
  (`event_loop.exit()`); используется supervisor'ом при остановке.
- **`light dev --detach` (0.22.0)**: подтверждает готовность через sidecar
  `.light/dev-instance.json` (до 45 с) и печатает фактические порты; при
  неудаче — `{"ok":false,…}` и код 1.
- **Иконки `<icon>` + крейт `light-fw-icons` (0.22.0)**: отдельный
  крейт-плагин (как `light-fw-ui`) с 1001 монохромной иконкой. Синтаксис:
  `<icon name="user" size="28" color="#2563EB" />`; `name` обязателен
  (неизвестное имя → плейсхолдер `□` и однократное предупреждение в stderr,
  в том числе в release-сборке), `size` — `font-size` в px и наследуется от
  родителя, если не задан. Ядро об иконках не знает: `light-gui` даёт
  generic-хук `EXTRA_FONTS`, PUA-глифы ищутся в extra-шрифтах раньше
  системного, чтобы иконки не «перехватывались» `seguisym`. Лицензии шрифта
  и глифов — в `NOTICE.md` крейта. Демо — `examples/icons-demo`.
- **DevTools: команды `dblclick`, `mouse-down`, `mouse-up`, `mouse-move`
  (0.22.0, фаза 5)**: доставка `Event::Dblclick`/`Mousedown`/`Mouseup`/
  `Mousemove` обработчикам через `light devtools`; `mouse-move` берёт
  координаты центра узла из раскладки (`0, 0`, если узла нет),
  `mouse-down`/`mouse-up` принимают `--button left|right|middle`
  (по умолчанию `left`).

### Fixed

- **Обрезка глифов из extra-шрифтов (0.22.0)**: вертикальные метрики строки
  теперь считаются по всей фолбэк-цепочке (`FontMetrics::line_metrics`), а не
  только по основному шрифту. У иконок `<icon size="28" />` срезались верхние
  ~2 px: базовая линия бралась из основного шрифта (`ascent` 22.72 px у
  Segoe UI), а глиф приходил из шрифта иконок (`ascent` 24.5 px), поэтому верх
  выходил за прямоугольник текста и обрезался (`canvas.clipped`). `measure`
  (layout) и `draw_text` (paint) используют один расчёт — глиф целиком внутри
  узла; высота строки без extra-глифов не изменилась.
- **Кастомные элементы в release-сборке (0.22.0)**: статический путь
  (`#[template]`) теперь вызывает `CustomElement::render` плагина и передаёт
  ему атрибуты (`{{ поле }}`, `:атрибут`) и дочерние узлы — раньше
  генерировался пустой `NodeKind::Custom`, поэтому `<tooltip>`, `<dialog>`,
  `<progress>` и `<toast-container>` из `light-fw-ui` были невидимы вне
  `light dev`. Финализация обоих путей вынесена в `finish_custom_render`.
- **`pointer-events` в compile-time `#[template]`**: CSS `pointer-events`,
  атрибут `pointer-events="none|auto"` и `:pointer-events` теперь попадают
  в `Style`; раньше поле молча терялось.
- **`light init`**: `.gitignore` нового проекта теперь содержит `.light/`
  (служебный каталог: lock, sidecar, agent-сессии); раньше только `target/`.
- **`light dev` (runtime-шаблоны): события `@dblclick`, `@mousedown`,
  `@mouseup`, `@mousemove`, `@keydown`, `@keyup` не доходили до
  обработчиков** — ключ runtime-дерева не совпадал со статическими ветками
  `dispatch`. Теперь все события из таблицы `docs/guide.md` доставляются по
  имени обработчика, как `@click`; у `<text>`/`<checkbox>`/`<radio>`/
  `<select>` заработали обработчики в runtime (раньше регистрировались только
  в статическом пути). Дополнительно: `mouseenter`/`mousemove` на узле с
  `@click` больше не вызывают click-обработчик.
- **pre-existing: обработчики с аргументами/выражениями** (`@click="digit('7')"`,
  `@dblclick="Dom::…"`) терялись в runtime-дереве `light dev`. Теперь шаблон
  без литерального `key` со сложным обработчиком рендерится статическим
  деревом (поведение как в release; разметка такого шаблона не
  hot-reload'ится), а с `key="..."` — работает и в runtime.
- **`v-model` и `@click` на одном элементе (0.22.0, фаза 5)**: writeback
  модели выполняется **до** пользовательского обработчика в обоих путях —
  static и runtime. `@click` у `<checkbox v-model="ok" @click="…">` видит уже
  новое значение, как в DOM; раньше runtime-путь вызывал
  `dispatch_by_name`/`invoke_handler` до `dispatch_vmodel`.
- **`light devtools key` (0.22.0, фаза 5)**: именованные клавиши принимаются
  без учёта регистра (`enter`, `Enter`, `ENTER`); раньше `enter`
  завершался ошибкой разбора.
- **`light devtools` и кириллица (0.22.0, фаза 5)**: ответ DevTools-сервера
  декодируется как UTF-8 (`Vec<u8>` + `String::from_utf8_lossy`). Раньше
  байты превращались в символы Latin-1, и `state`/`find`/`tree` печатали
  mojibake (`Ð’Ð²ÐµÐ´Ð¸Ñ‚Ðµ`). Регрессионный тест — loopback-сервер с
  кириллицей в ответе.
- **Встроенный шаблон `cli.md` (0.22.0, фаза 5)**:
  `crates/light-cli-core/assets/templates/cli.md` синхронизирован с
  `docs/cli.md` — гейт `assets_templates_match_repo_docs` падал после
  docs-коммита (`f1c7061`). Файл записан с LF, как требует `.gitattributes`.

### Changed

- **Ключ узла с обработчиком в runtime-дереве** (`light devtools tree/find`) —
  имя первого обработчика по приоритету `@click` → `@dblclick` → `@mousedown`
  → `@mouseup` → `@mouseenter` → `@mouseleave` → `@mousemove` → `@keydown`
  → `@keyup` (раньше — только `@click`/`@mouseenter`, иначе позиционный
  `.0.1`). Скрипты, адресовавшие такие узлы позиционным ключом, нужно
  обновить на имя из `find`.
- **`light dev`**: убран фолбэк портов Web UI (+1..+10) — порты
  фиксированные, при занятости не-Light процессом команда завершается с
  кодом 1.
- **Майлстоун 0.21.0 переименован** в «UI Foundation: Widgets & Overlays»:
  CSS-скоуп (каскады, внешние `.css`, `<icon>`) выделен в отдельный релиз
  **0.22.0 — CSS Foundation & Icons**; Data & Metrics и quick wins
  (`--pre`, `{{}}`, semver-матчер) сдвинуты на **0.23.0** (см. `docs/ROADMAP.md`).

### Docs

- `docs/guide.md`: новый подраздел «CSS-стили (`<style>` и
  `<link rel="stylesheet">`)» — синтаксис, приоритет атрибутов,
  поддерживаемые свойства, `!important`/специфичность, ограничения.
- `docs/guide.md`: `SET_STATE` описан как рабочий (через `inject_state`),
  сняты устаревшие ограничения `find` (статическое дерево) и
  `move`/`move-leave` (runtime-templates) — оба работают с 0.21.0.
- `docs/ROADMAP.md`: версии 0.21/0.22/0.23 приведены в соответствие
  с фактическим скоупом; этапы Strangler Fig (0.20.0) отмечены выполненными.
- `docs/TODO_TESTS.md`: T2/T3/T4 помечены выполненными, T10 — закрыт
  синхронизацией фикстуры с ядром 0.21.
- `docs/guide.md`: hot-reload — рекурсивный watcher, `.html`/`.css`/`.png`,
  зависимости `<include>`/`.css` по mtime; новый подраздел «Один экземпляр,
  фиксированные порты, остановка»; `SHUTDOWN` в таблице протокола;
  `<include>` в runtime-шаблонах.
- `docs/cli.md`: `--stop`, `--detach` с фактическими портами, фиксированные
  порты без фолбэка, коды возврата 1/2.
- `docs/quickstart.md`: `light dev --stop` и правило одного экземпляра.
- `docs/ROADMAP.md`: 0.22.0 — single-instance, runtime CSS и hot-reload
  зависимостей отмечены выполненными; фолбэк портов 0.18.0 помечен удалённым.
- `docs/guide.md`: раздел «Иконки (`<icon>`, light-fw-icons)» — подключение,
  атрибуты `name`/`size`/`color`, наследование размера, линейное
  масштабирование, отсутствие относительных единиц, ограничения (CSS-классы
  на `<icon>` не применяются), одинаковый рендер в dev и release.
- `docs/guide.md`: таблица «Компоненты и крейты» — строка `light-fw-icons`.
- `docs/ARCHITECTURE.md`: `light-fw-icons` в таблице крейтов; generic-хук
  `EXTRA_FONTS` в описании `light-gui`.
- `docs/RELEASING.md`: 17-й публикуемый крейт `light-fw-icons`; чек-лист
  0.22.0 — поднять `core` до `^0.22` (в `Cargo.toml`, `core_version_req`,
  `registry.toml`).
- `docs/TODO_TESTS.md`: известное ограничение — свободная `font::measure`
  (только основной шрифт) для ширины переносов/подписей.
- `docs/guide.md`: события — в `light dev` все 9 событий доставляются по имени
  обработчика (явный `key` не нужен), ключ узла и приоритет обработчиков,
  fallback сложных выражений на static; обновлён блок команд
  `light devtools` (`dblclick`, `mouse-down`/`mouse-up`, `move`/`move-leave`,
  `mouse-move`); исправлена сигнатура `@mousemove` (`x: f32, y: f32`).
- `AGENTS.md`: пункт «Стабильные ключи» — полный список событий, приоритет
  ключей и static-fallback сложных обработчиков.
- `docs/ARCHITECTURE.md`: доставка событий в `runtime-templates`
  (`data-event-<event>`, `invoke_handler`, `dispatch_by_name`).
- `docs/guide.md`: формы — `v-model` и обработчик на одном элементе
  (writeback до `@click`, обработчик видит новое значение); DevTools —
  `click` выполняет настоящий клик, поэтому валидация формы поглощает
  событие отправки.

## [0.21.0-alpha.2] - 2026-12-02

### Fixed

- **vdom**: `v-if="false"` теперь **пропускает** узел, а не прерывает
  построение всего списка детей. Соседи в Row/Column рендерятся независимо
  от состояния v-if других детей. До фикса `<tooltip v-if="false">` внутри
  колонки убивал весь остаток поддерева (включая toast-container). Тест:
  `v_if_false_skips_siblings_stay_rendered`.
- **ui/toast**: `show_toast` вызывает `WindowCommand::Invalidate` при
  добавлении — UI перерисовывается сразу после клика, без ожидания
  внешнего события (hover, resize).
- **ui/tooltip**: tooltip принудительно ставит `pointer-events: none` —
  больше не перехватывает события мыши и не вызывает flicker
  (показать → перехватить → скрыть → показать…).
- **ci (pre-existing)**: `std::io::Error::other()` вместо `Error::new(ErrorKind::Other, …)`
  в `crates/light-gui/src/devtools/server.rs:89` (clippy::io_other_error,
  `16b7dd0`).
- **ci (pre-existing)**: image-тест
  `runtime_image_decodes_and_lays_out` — skip-guard: при недоступности
  файловой системы (sandbox / CI macOS) тест логирует `note: skipping`
  и завершается без panic (`16b7dd0`, `fb1f825`).
- **ci (pre-existing)**: `#[derive(Default)]` для `ToastManager`
  (clippy::derivable_impls, `4beaf87`).
- **cli (registry)**: bundled-реестр (`registry.toml`) и core-требования
  компонентов `light-fw-element-form` / `light-fw-behavior-validation`
  выровнены до 0.21.0-alpha.2 (`core = "^0.21"` в `[package.metadata.light]`) —
  устранено ложное «несовместим» в `light doctor` для проектов, созданных
  через `light init --with form` / `--with validation`. Регресс-тест:
  `bundled_registry_versions_track_workspace`.

- **`light search`**: исправлен prefix-фильтр — теперь принимается ядро
  `light` (ранее только крейты с префиксами `light-fw-`, `light-widget-`
  и т. п.); чужие крейты (`light-account`, `light-sdk`, `light-macros`)
  по-прежнему отсечены.
- **`light doctor`**: восстановлено обнаружение установленных компонентов
  по `Cargo.toml` (через built-in-реестр); унифицировано правило
  совместимости pre-release — ядро `0.21.0-alpha.1` считается `0.21.0`
  при матчинге требования (pre-release срезается у текущей версии ядра,
  а не у требования).
- **gui (stub spawn)**: stub `spawn` не паникует — задача не выполняется
  и вызов теряется (аналог `post_to_ui`); деградация вместо паники.
- **vdom (absolute layout)**: контейнеры с авто-шириной, которые родитель не
  растягивает (включая абсолютную позицию), размеряются по max-content
  детей, а block-дети измеряются рекурсивно и сообщают max-content, а не 0.
- **gui/a11y (NodeId)**: `NodeId` теперь выводится из пути элемента, поэтому
  дублирующие ключи виджетов перестают конфликтовать (регресс: два
  progress, два toast, empty-key корень).
- **macros (v-model)**: `dispatch_vmodel` теперь обрабатывает `TextField` —
  ввод текста в `<text>` в режиме runtime-templates записывает значение в
  reactive-поле (через `data-v-model`); простые пути (без точек), вложенные
  пути продолжают обрабатываться статическими ветками `dispatch`. Тест:
  `runtime_textfield.rs` (3 теста).
- **cli (check)**: `titlebar` добавлен в `STANDARD_TAGS` — стандартные
  шаблоны (counter/todo/calculator) теперь проходят `light check --strict`
  без «неизвестный тег titlebar». Тест:
  `standard_tags_include_image_and_core_virtual_tags`.
- **gui (paint)**: код отрисовки форм (checkbox/radio/select) гейтится за
  фичами элементов (`elements-checkbox` / `elements-radio` /
  `elements-select`) — при минимальном наборе фич `light-gui` исчезают
  предупреждения dead-code / unused-import; поведение при `--all-features`
  не изменено.
- **workspace**: удалена nightly-only таблица `[workspace.lints.cargo]`
  (давала предупреждение `unused manifest key lints.cargo` на stable);
  заменена пустой таблицей `[workspace.lints]`.

### Added

- **vdom/style**: новое свойство `pointer-events` (`auto` / `none`) и
  динамическая привязка `:pointer-events`. Узлы с `pointer-events="none"`
  исключаются из hit-test (hit_test.rs, query.rs) — они рендерятся, но не
  получают события мыши. Полезно для тултипов, прогресс-баров и других
  оверлеев.
- **cli / cli-core**: Настраиваемый реестр (`registry` в `light.config.json`:
  `url`, `download_url`, `docs_url`; дефолты — crates.io). Новые файлы
  `registry_config.rs`, `metadata.rs`; расширен trait `RemoteRegistry`
  (методы `owners`, `download_crate`).
- **cli**: `light search` расширен флагами `--yes` (авто-выбор + скачивание
  `.crate` + валидация `[package.metadata.light]`, exit 0/1), `--json`
  (машино-читаемый вывод), `--limit`, `--path`. Ранжирование: официальный →
  совпадение имени с запросом → загрузки. Официальность определяется по owners
  (аккаунт `gifoff`); `already_installed` — по `[dependencies]` в `Cargo.toml`.
- **cli-core**: модуль `metadata` — извлечение и валидация метаданных из
  скачанного `.crate` (NoMetadata/IncompatibleCore — фатальные; EmptyProvides/
  Conflict — предупреждение с подтверждением).
- **docs**: docs/guide.md (строки `pointer-events` / `:pointer-events` в
  таблице стилей, подраздел «Оверлеи, которые не перехватывают мышь»,
  уточнение семантики `v-if` в разделе «Директивы»), docs/ARCHITECTURE.md
  (упоминание v-if skip в описании слоя `vdom`), docs/TODO_TESTS.md
  (записи о pre-existing CI-фиксах).

- **docs**: docs/cli.md (флаги `light search`), docs/guide.md (раздел
  «Настраиваемый реестр»), README.md (примеры `light search --yes`/`--json`).

- **`light init`**: единый `AGENTS.md` вместо папки `docs/`. Сгенерированный
  файл собирается из правил агента (из корневого `AGENTS.md`), quickstart,
  DevTools-раздела и CLI-референса; в скелете проекта больше не создаётся
  папка `docs/` (шаблоны остаются в дереве крейта как источник для
  инлайнового слияния). Для headless-проектов DevTools-раздел заменяется
  примечанием: GUI/DevTools в headless-сборке недоступны.

### Changed

- **`light-ui` → `light-fw-ui`** (`chore!`, breaking): переименован UI-крейт
  для унификации префикса внутренних компонентов. Публикуется как
  `light-fw-ui` (`0.21.0-alpha.1`); ранее выпущенный `light-ui` (`0.21.0-alpha.1`)
  yanked на crates.io.

### Known limitations

- **cli (search/add)**: `light search` и `light add` показывают последнюю
  **stable**-версию компонента (`max_stable_version.or(max_version)`), а не
  pre-release. Alpha-компоненты подключаются через `light init`
  (alpha-диапазон) или явным указанием версии (`light add <компонент> <версия>`).
  Показ pre-release в search/add — флаг `--pre`, цель 0.23.0.

### Docs (E2E 0.21.0)

- docs/guide.md: раздел DevTools приведён к фактическому поведению —
  `SET_STATE` работает через `inject_state`, `find` ищет по runtime-дереву,
  `move`/`move-leave` работают с `runtime-templates` (см. `[Unreleased]`).
- docs/TODO_TESTS.md: T2/T3/T4 закрыты, T10 — фикстура синхронизирована
  с ядром 0.21.

<!-- Этап 6: Modularity-буллеты этапов 1 и 4 перенесены в [0.20.0] выше. -->

## [0.21.0-alpha.1] - 2026-11-25

### Added

- **Tooltip и Toast виджеты** (`crates/light-fw-ui/`).
  Готовые элементы `light-fw-ui` поверх `light-fw-core` + `light-gui`:
  `<tooltip>` (позиционирование `position/top/right/bottom/left`, `z`,
  `pointer-events="none"` по умолчанию) и `<toast>` (аналогичная семантика).
  Зарегистрированы через Plugin API (`linkme::distributed_slice(REGISTERED_COMPONENTS)`),
  подключаются в проекте через `[package.metadata.light.provides] elements = ["tooltip"]`.
- **Флаг `light init --headless`**: порождает проект без GUI (зависимость только
  `light-fw-core` с `default-features = false`), для чистой реактивной логики.
- **Флаг `light dev --detach`**: фоновый запуск с DevTools-сессией; печатает JSON
  `{ok, pid, devtools_port, web_port, log}` и возвращает терминал — агент может
  затем использовать `light devtools` (shot / find / click / move / move-leave / state).
- **Поддержка `pointer-events` в Layout** (`crates/light-vdom/`): атрибут
  `pointer-events="none"` делает узел и его поддерево прозрачными для указателя
  (хит-тесты их пропускают), что позволяет вкладывать кликабельный текст внутрь
  неинтерактивного контейнера и наоборот.
- **Dialog виджет** (`crates/light-fw-ui/src/widgets/dialog/`). Готовый элемент
  `<dialog>` поверх `light-fw-core`: оверлей с `position=absolute`, по умолчанию
  отступ 50px от верхнего левого угла, белый фон, рамка 2px `#888888`, padding 16,
  z=5000 (явный `z="…"` переопределяет дефолт). Видимость через `v-if`.
  Позиционирование: `position/top/right/bottom/left` (явные атрибуты
  переопределяют дефолтное позиционирование). Зарегистрирован через Plugin API,
  подключается через `[package.metadata.light.provides] elements = ["dialog"]`.
  Требует `use light_fw_ui as _;` в бинарнике (linkme gotcha).
- **ProgressBar виджет** (`crates/light-fw-ui/src/widgets/progress_bar/`). Готовый
  элемент `<progress>` с FLOW layout (fill растягивается на `value/max * 100%`
  ширины). Атрибуты: `value` (f32, дефолт 0.0), `max` (f32, дефолт 100.0),
  `color` (цвет fill, CSS-имена + hex, дефолт `#22C55E`), `background` (цвет
  трека, дефолт `#E5E7EB`), `height` (px, дефолт 10). Feature flag:
  `widget-progress` (включён по умолчанию). Зарегистрирован через Plugin API,
  подключается через `[package.metadata.light.provides] elements = ["progress"]`.
  Требует `use light_fw_ui as _;` в бинарнике.

### Changed

- **`light-fw-ui` теперь регистрирует 4 компонента** (Tooltip, Toast, Dialog,
  ProgressBar) вместо 2 (до 0.21.0-alpha.1).

### Fixed

- **Runtime-регистрация плагинов на pre-release ядре**
  (`crates/light-vdom/src/plugins.rs`): `parse_triple` теперь игнорирует
  pre-release (`-…`) и build-метаданные (`+…`) — alpha-ядро
  `0.21.0-alpha.1` считается своим release-триплетом `(0, 21, 0)`. До фикса
  `check_core_version` возвращал Err («не удалось разобрать версию ядра
  "0.21.0-alpha.1"») и runtime выбрасывал ВСЕ кастомные элементы (progress,
  dialog, tooltip, toast). Ядро (`core`) в манифесте light-fw-ui поднят до
  `"^0.21"`, все 4 фабрики (`tooltip`, `toast-container`, `dialog`,
  `progress`) теперь требуют `^0.21`. Семантика матчера не изменилась:
  формат требования остаётся `^MAJOR.MINOR[.PATCH]`, для 0.x действует
  minor-floor, настоящий semver — отдельный ticket.
- **z-порядок для тултипов** (`crates/light-fw-ui/src/widgets/tooltip/mod.rs`):
  корень `<tooltip>` получает `style.z = 1000` **только если атрибут `z` отсутствует**;
  явный `z="…"` переопределяет дефолт (фреймворк — механизм, пользователь — политика).
  `reorder_by_z` в `Layout::build` делает устойчивую сортировку братами по `style.z`,
  поэтому плоский paint-цикл рисует элемент с высоким `z` последним — сверху.
  Два unit-теста: `default_z_is_1000`, `explicit_z_overrides_default`.
- **`v-if` не ломает соседние узлы** (`crates/light-vdom/src/runtime/`):
  условие `v-if="false"` теперь убирает только узел, а не смещает ключи братьев
  (стабильные ключи в runtime-режиме: имя обработчика `@click`/`@mouseenter` →
  позиция; см. `normalize_click` в `runtime/custom.rs`).
- **`light devtools move` / `move-leave` для runtime-обработчиков**
  (`crates/light-fw-cli-core/src/cmd_devtools.rs` + `crates/light-vdom/src/runtime/`):
  команды `move --key <K>` / `move-leave --key <K>` теперь работают в режиме
  `runtime-templates` — триггерятся `@mouseenter`/`@mouseleave` через
  `invoke_handler`, а не только через `dispatch_custom_event` (это было единственной
  возможностью проверить тултипы headless'ом до этой правки).

## [0.20.2] - 2026-11-21

### Fixed

- **Layout: авто-ширина текстовых контейнеров** (`crates/light-vdom/src/layout/`).
  Колонка `Column` с auto-шириной, чьё содержимое состоит только из атомарных
  узлов (текст, поле, изображение — например `<div>{{ count }}</div>` из
  runtime-шаблона), при родителе с `align-items != start` получала нулевую базу
  ширины, и внутренний текст (`width=100%`) обнулялся — глиф не рендерился.
  Теперь такие контейнеры авторазмериваются по max-content (аналог хедеров
  `h1`–`h5` и кнопок). Новый предикат `is_text_container` в `base.rs`; условие
  `!stretch_w` исключает контейнеры, которые родитель уже растягивает.
- **DevTools Shot: устаревший framebuffer** (`crates/light-gui/src/window/devtools.rs`).
  В headless-режиме (NullBackend) нет `RedrawRequested` от winit, поэтому
  framebuffer мог устареть, и `shot` кодировал предыдущий кадр. Перед чтением
  `frame_mut()` теперь вызываются `window.invalidate()` + `window.redraw()`,
  что гарантирует актуальный кадр.
- **Тест `runtime_text_updates_after_click`** (`crates/light-core/tests/`).
  Обновлён для проверки дерева, возвращаемого `render_dynamic` (runtime-данные),
  а не статического `render()`.

## [0.20.0] - 2026-11-20

### Added

- **Модульность (Strangler Fig, этапы 1–5):** `light-fw-core` декомпозирован
  на пять слоёв:
  - `light-reactivity` — сигналы (`Property`, `Proxy`, `Observer`, `Watcher`,
    `watch`) и `Collection`;
  - `light-vdom` — VDOM, layout, DOM, runtime, plugins, validation;
  - `light-gui` — GUI-слой: окно на winit, a11y-мост (AccessKit),
    `file_dialog`, `async_runtime`, devtools-инфраструктура, render-абстракция;
  - `light-render-cpu` — программная отрисовка через `softbuffer`;
  - `light-render-gpu` — аппаратный рендер через `pixels` (wgpu/naga).
  Публичный API 0.19.x сохранён: ядро реэкспортирует все модули под прежними
  именами (`light_fw_core::window`, `light_fw_core::reactive` и т.д.).
- **Headless by default:** `light-fw-core` теперь собирается без окон, winit,
  softbuffer/pixels и a11y-интеграции **по умолчанию** (`default =
  ["elements-basic"]`). Дерево зависимостей headless-сборки (`--no-default-features`
  или `default-features = false` у потребителя) не содержит ни `winit`, ни
  `softbuffer`/`pixels`/`wgpu`, ни `accesskit*`, ни `rfd` — только реактивность,
  VDOM/layout, макросы и light-gui без фич (stub). Подтверждено E2E-тестом
  (`C:\Temp\light-plugin-e2e\stage8-headless`): `cargo tree` чистое.
- **CLI/API без GUI:** новый приёмник для «чистой» работы — фасад
  `light-fw` остаётся для GUI-приложений (default-фичи включают окно +
  softbuffer + a11y), а headless-код использует `light-fw-core` с
  `default-features = false`. Раздел «API/CLI без GUI» — в `docs/guide.md`.

### Changed

- **default-фичи `light-fw-core`:** было
  `["elements-basic", "window", "softbuffer-backend", "a11y-winit"]` → стало
  `["elements-basic"]`. GUI-режим включается явными фичами `window` /
  `softbuffer-backend` / `wgpu-backend` / `a11y-winit`.
- **default-фичи `light-fw`:** без изменений
  (`["elements-basic", "window", "softbuffer-backend", "a11y-winit"]`) —
  фасад продолжает быть GUI-first, что важно для `light init`/`light dev`.
- **Breaking change: payload'ы ошибок.** В `light_fw_core::error::Error`
  варианты `Window`, `CreateWindow`, `Surface`, `Texture`, `Softbuffer`
  теперь хранят текст ошибки (`String`), а не типизированные
  `winit::error::*` / `pixels::*` / `softbuffer::SoftBufferError`. Ядро не
  зависит от этих крейтов напрямую; обратная совместимость 0.19.x на уровне
  текста ошибок (`Display`) сохраняется. Это допустимо для 0.20.0, так как
  архитектура сильно меняется (модульность + headless).
- **`[workspace.package] version` → 0.20.0** и все path-зависимости в корне
  воркспейса обновлены до 0.20.0; `Cargo.lock` синхронизирован.

### Docs

- `docs/ARCHITECTURE.md`: описана 5-слойная структура после Strangler Fig
  (reactivity / vdom / gui / render-cpu / render-gpu) и принцип
  Headless-by-default.
- `docs/guide.md`: раздел «API/CLI без GUI» — минимальный пример использования
  `light-fw-core` с `Property` и `watch` без окон (совпадает с E2E-тестом).
- `README.md`: таблица крейтов обновлена (все 5 новых слоёв), блок features
  дополнен описанием headless-режима.

## [0.19.0] - 2026-11-16

### Added

- **Plugin API**: `CustomElement` trait, `linkme` registry, `NodeKind::Custom`, runtime `on_event` dispatch. Сторонние крейты могут добавлять собственные HTML-теги без форка ядра.
- **Макрос** `#[component(tag = "...")]` (крейт `light-fw-macros`) для регистрации кастомных тегов.
- **CLI**: `light check` — 5 категорий (установлено, доступно, неизвестно, не используется, конфликты).
- **CLI**: `light add --force` + разрешение конфликтов в `light.lock` (секция `[plugins]`).
- **CLI**: auto-discovery кастомных тегов в `light dev` (TTY → prompt, non-TTY → auto-install, `--no-auto-install` → instructions only).
- **Example**: `examples/plugin-demo` с демонстрационным тегом `<datepicker />`.

### Fixed

- `gen_custom_element` (токен-синтаксис).
- `light check` graceful fallback при ошибке `cargo metadata`.
- `session.rs` (macOS флейк).

### Docs

- Обновлены `docs/cli.md`, `docs/guide.md` (раздел «Плагины и кастомные теги»), `AGENTS.md` (правила CI и Pre-existing failures).
- `README.md`: статус 0.19.0 + упоминание Plugin API.
- `docs/ROADMAP.md`: 0.19.0 отмечена как выполненная.

## [0.18.0] - 2026-11-13

### Added

- **cli / devtools-web**: Новый крейт `light-fw-devtools-web` (publish=false, CLI-only):
  лёгкий HTTP-сервер на `tiny_http` (без tokio/axum/tungstenite) с браузерным
  интерфейсом для инспекции VDOM/State и отправки команд (click/type/key/screenshot).
  Поднимается `light dev` на `127.0.0.1:9228` (порт: `--web-port` >
  `dev.devtools.web.port` > дефолт 9228; `--no-web` отключает). При
  недоступности TCP DevTools (9229) API возвращает `{"error":"devtools not running"}`,
  фронтенд показывает «Ожидание приложения…» и авто-реконнектится через SSE.
- **cli**: Флаги `light dev --no-web` и `light dev --web-port <ПОРТ>`.
- **cli**: Приоритет флагов: `--no-web` > `--web-port` > `dev.devtools.web.{enabled,port}` > дефолт (true/9228). При занятости порта — fallback +1..+10.
- **api**: HTTP API: `GET /api/tree`, `GET /api/state`, `POST /api/command`,
  `GET /api/events` (SSE, 500 мс).

### Changed

- **docs**: docs/cli.md (флаги `--no-web`/`--web-port`), docs/guide.md
  (раздел «Web UI DevTools»), README.md (упоминание + скриншот), AGENTS.md
  (буллет про браузерный UI).

### Fixed

- **devtools-web**: исправлен JSON-контракт Web UI. Раньше `app.js` читал
  `.data`, а сервер отдавал `.result` → панели VDOM/State показывали «undefined».
  Теперь HTTP → `{ok, result}`, SSE → `{kind, data}`. `POST /api/command`
  возвращает `result` как объект (не как JSON-строку).
- **docs**: исправлена ссылка на скриншот в `docs/guide.md`
  (`docs/assets/webdevtools.png` → `assets/webdevtools.png`).
- **devtools-web**: `docs/assets/webdevtools.png` заменён на живой
  скриншот с VDOM-деревом (previously placeholder).

## [0.17.7] - 2026-11-12

### Fixed

- **docs**: осстановлена кодировка UTF-8 в README.md, docs/README.md и docs/ARCHITECTURE.md (были повреждены при редактировании через PowerShell).
- **docs**: обновлены версии до 0.17.7, исправлен namespace light → light-fw в таблице крейтов и примерах кода.
- **docs**: quickstart.md, guide.md, cli.md актуализированы под текущие реалии (light-fw = 0.17, 
run_with_config, windows_subsystem).

## [0.17.6] - 2026-11-12

### Changed

- **core / cli-core**: В release-сборке ядро Light больше не пишет отладочные
  строки в консоль (`light: cold start — …`, `light: loaded fallback font …`) —
  они видимы только в debug. Закрыты `cfg!(debug_assertions)` гейтами
  (font.rs, window/mod.rs).
- **cli-core / examples**: В шаблоны `light init` и все `examples/*/src/main.rs`
  добавлена первая строка
  `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` — в
  release-сборке Windows-приложение больше не открывает консольное окно,
  а в debug консоль остаётся для логов.
- **docs**: Все разделы «Сборка и запуск» (README.md, docs/quickstart.md,
  docs/guide.md, docs/cli.md) теперь CLI-first: основной путь — `light dev`
  и `light build`, ручной `cargo run` — как альтернатива. В quickstart.md
  добавлены два новых раздела: «Как скрыть консольное окно в релизе?»
  (с рецептом `windows_subsystem`) и «Как добавить иконку файлу .exe
  (в Проводнике)?» (рецепт `winres` + `build.rs`).
- **docs/cli.md**: Удалены фантомные команды `light edit` и `light backup`
  (их нет в коде). Исправлено: `--template dashboard` → только `counter`,
  `todo`, `calculator`; дополнены флагом `light dev` (`--clean`,
  `--preserve-state`, `--no-auto-install`, `EXTRA...`); флагом `light build`
  (`--no-release`, `--no-auto-install`, `--no-default-features`); `light vendor`
  (`--dry-run`, `--offline`); `light publish` (`--no-verify`, `--yes`,
  `--skip-gates`); подкоманды `light devtools layout` и `session start`.

## [0.17.5] - 2026-11-12

### Fixed

- **cli / core**: DevTools CLICK (и TYPE, KEY) по авто-позиционным ключам
  (`.0.1`, `.0.0.0`): тело wire-запроса содержало избыточный глагол
  (`click .0.1`), из-за чего сервер читал key = `"click .0.1"` и dispatch
  никогда не совпадал → всегда `ok:false`. Тело теперь содержит только ключ:
  `CLICK .0.1`. Аналогично исправлены TYPE (`{key} {text}`) и KEY
  (`{key} {name}`).
- **core**: `handle_devtools_command` (Click): добавлен fallback — если
  статическая `dispatch` вернула `false`, вызывается
  `component.dispatch_vmodel(&key, &event)` (прямое дерево по
  `vnode.key == key` + `data-v-model`). Покрыт интеграционным тестом
  `dispatch_vmodel_fallback_with_positional_key`.
- **cli-core**: `run_with_progress`: stdout/stderr дочернего процесса
  перехватываются (`Stdio::piped()`) и накапливаются в фоновых потоках —
  на экране виден только спиннер (без размазывания от вывода `cargo build`).
  При ненулевом коде выхода накопленный вывод печатается в stderr.

### Added

- **core**: Интеграционный тест `dispatch_vmodel_fallback_with_positional_key`
  (runtime_checkbox.rs) — проверяет fallback-путь devtools CLICK.

## [0.17.4] - 2026-11-11

### Fixed

- **fw-macros**: Удалены `#[cfg(feature = ...)]` гейты из генерируемого кода
  `dispatch_vmodel` (макрос `#[proxy]`). Варианты `NodeKind::Checkbox`, `Radio`,
  `Select` всегда присутствуют в enum независимо от фич вызывающего крейта;
  cfg-гейт оценивался относительно фич *вызывающего* крейта, и при их отсутствии
  ветка `match` компилировалась вне — live-клик по `<checkbox>` всегда возвращал
  `false`. Добавлен интеграционный тест `runtime_checkbox.rs`.

### Added

- **cli-core / cli**: Индикаторы прогресса в `light build` и `light dev`:
  `⏳ Сборка (cargo build --release) (Nс)` обновляется каждые 2 с во время
  блокирующего cargo-вызова; автоустановка компонентов показывает
  `⏳ Установка <crate>…` → `→ cargo check…` → `✅ Компонент установлен.`
  Новый метод `CommandRunner::run_with_progress` со спиннером-потоком.

## [0.17.3] - 2026-11-11

### Fixed

- **html**: Удалён UTF-8 BOM (байты `EF BB BF`) в начале шаблона в `light_fw_html::parse`.
  Файлы, сохранённые с BOM (например, «Блокнотом» или редакторами по умолчанию Windows),
  давали символ `\u{FEFF}` в начале строки, который парсер превращал в отдельный
  корневой текстовый узел. Из-за этого единственный корневой `<window>` переставал быть
  единственным корнем, и приложение падало с ошибкой
  `неизвестный элемент <window>`. Теперь BOM игнорируется до разбора; добавлен
  регрессионный тест `parses_source_with_bom`.
- **fw-core**: Фича `window` теперь также пробрасывает `light-fw-macros/template-window`,
  чтобы сторона макроса (`#[template]`) включалась синхронно с рантаймом.

## [0.17.2] - 2026-11-11

### Fixed

- **cli**: Автоподгрузка компонентов (`light build` / `light dev`) теперь явно
  уважает дефолтные фичи метакрейта `light-fw`: опция `default_features: true`
  прописана в обоих вызовах (`plan_add` и `apply_add`), так что при автоматической
  установке компонента (например `<checkbox>` → `light-fw-element-form`) строка
  `light-fw = "0.17"` превращается в
  `{ version = "0.17", features = ["elements-form"] }` **без**
  `default-features = false`. Добавлено поле `AddOptions::default_features`
  (значение по умолчанию `true`) и регрессионный тест полного цикла мутаций
  автоподгрузки (`edit.rs`). Повторно подтверждено поведение, исправленное в
  0.17.1: дефолтные элементы (`<window>` и др.) не сломаны при добавлении
  компонентов.

## [0.17.1] - 2026-11-11

### Fixed

- **cli**: `light add` и `light init` больше не добавляют в `Cargo.toml`
  `default-features = false` для метакрейта `light-fw`: при добавлении фичи
  строковая запись `light-fw = "0.17"` превращается в
  `{ version = "0.17", features = [...] }` без отключения дефолтных фич
  (`<window>` и другие базовые элементы продолжают работать). Явно прописанный
  пользователем `default-features = false` сохраняется как есть. Добавлены
  регрессионные тесты (`edit.rs`, `init.rs`).
- **cli**: Исправлены устаревшие тестовые фикстуры в `edit.rs` — переименование
  метакрейта `light` → `light-fw` (в старых проектах ещё мог встречаться
  `light`).
- **cli**: В **неинтерактивном режиме** (CI, пайплайн, `echo Y | light build`)
  `light build` / `light dev` больше не зависают на блокирующем чтении stdin:
  недостающие компоненты устанавливаются автоматически с логом
  `light: auto-installing <component>`. В интерактивном режиме (stdin — TTY)
  по-прежнему спрашивает «(Y/n):».
- **components**: Обновлено требование к ядру в манифестах компонентов
  `light-fw-element-form` и `light-fw-behavior-validation` (`core = "^0.6"` →
  `^0.17`), что устраняло ложный отказ `light add` в workspace-разработке, где
  компонент разрешается из локального каталога `crates/`.

### Added

- **cli**: Флаг `--no-auto-install` для `light build` и `light dev`: показывает
  список недостающих компонентов и инструкции `light add`, но не устанавливает
  их автоматически.

## [0.16.3] - 2026-11-10

### Fixed

- **vdom**: Невалидное значение `align-items` (например, опечатка) больше не вызывает панику в debug-сборке. Вместо этого выводится warning в stderr, и используется значение по умолчанию `start`.
- **window**: Дефолтная иконка окна заменена на новый логотип (128x128 RGBA, синий шеврон). Зашита в бинарник через `include_bytes!` (без PNG-декодера).

### Changed

- **docs**: Финальная синхронизация документации по итогам релизов 0.16.0–0.16.3:
  раздел «Сборка и запуск» (`docs/quickstart.md`, сокращённый абзац в
  `README.md`, подраздел в `docs/guide.md`); упрощены пункт 2 (скриншот) и
  пункт 9 (центрирование заголовков) в `AGENTS.md`; в `docs/guide.md` —
  подраздел «Сохранение скриншота» (три формы `--path` + примеры редиректа),
  подраздел «Заголовки h1–h5 при align-items», уточнение о реальных датах
  в `summary.md`.

## [0.16.2] - 2026-11-09

### Fixed

- **`layout`: заголовки `<h1>`–`<h5>` при `align-items=center`** — ширина
  заголовка вычислялась как 0 (текст обрезался/«исчезал»). Теперь узлы `h*`
  (Column с тегами h1–h5) измеряются в бесконечном контент-боксе и получают
  max-content-ширину, после чего центрируются по cross-оси; дочерние
  Percent-тексты растягиваются до фактической ширины. Реализация — в
  контейнерной ветке раскладки (Button-arm model); добавлены 3 интеграционных
  теста (`heading_h1_gets_positive_width_under_align_items_center`,
  `headings_h1_to_h5_all_get_positive_width_when_centered`,
  `plain_div_with_centered_text_is_not_max_content_sized`).
- Документация синхронизирована с поведением 0.16.x DevTools: `AGENTS.md`
  (раздел «Testing UI with DevTools» — автоименование `shot --path`, сырой
  base64 в stdout, читаемые ошибки, новый пункт о центрировании заголовков),
  `README.md` (раздел «Agent-friendly DevTools»), `docs/guide.md`
  («Сохранение скриншота», реальные `Started`/`Ended` RFC3339 в `summary.md`,
  «Заголовки h1–h5 при align-items»).

## [0.16.0] - 2026-11-08

### Added — Agentic DevTools

- **`light devtools <cmd>`**: headless-инструменты для ИИ-агентов, общаются с
  запущенным приложением по DevTools TCP-порту (по умолчанию 9229; все
  принимают `--port` и `--json`):
  - `tree` — JSON-дерево VDOM (ключи, теги, текст, дети).
  - `layout` — плоская раскладка с координатами `x,y,w,h`.
  - `find --tag <t> --text <s> --attr k=v` — поиск элемента по тегу/тексту/
    атрибутам → `{key, tag, rect}`. Кнопка ищется по её подписи.
  - `state` — JSON-снимок реактивных полей (протокольная `SNAPSHOT`).
  - `click --key <key>` — симуляция клика по ключу узла.
  - `type --key <key> "text"` — ввод текста в поле.
  - `key --key <key> Enter|Tab|Escape` — именованная клавиша фокусному узлу.
  - `shot [--path <dir>]` — PNG-скриншот (base64 на stdout или в каталог).
  - `session start|stop` — управление session recorder.
- **Session Recorder**: `.light/agent-sessions/<id>/` с `actions.jsonl`
  (время, команда, аргументы, результат, ссылка на скриншот), каталогами
  `screenshots/` и `state/`, и генерацией `summary.md` при остановке.
- **`light dev --agent`**: автоматически создаёт сессию до spawn приложения,
  логирует команды DevTools во время работы и пишет `summary.md` при выходе.
- **Новые протокольные команды** TCP-сервера DevTools: `TREE`, `LAYOUT`,
  `FIND <json>`, `TYPE <key> <text>`, `KEY <key> <name>`, `SHOT`.
- Публичные хелперы `light-fw-core`: `VElement::collect_plain_text_public`
  (поиск кнопки по подписи), `serialize_tree`, `serialize_layout`,
  `find_element`, `encode_screenshot`.

### Notes

- Флаг `--coords` из черновика ТЗ намеренно **не** реализован (анти-фантом):
  позиционирование идёт только по стабильным ключам узлов.
- Документация обновлена: `AGENTS.md` (раздел «Testing UI with DevTools»),
  `docs/guide.md` (CLI-обёртка + «Автоматизированное тестирование с ИИ»),
  `README.md`, `docs/ROADMAP.md`.

## [0.15.5] - 2026-11-08

### Fixed

- **Layout**: Колонки (`Column`) больше не получают принудительный `width=100%` внутри `align-items="center"`. Текстовые узлы (и любые auto-sized Column) теперь корректно центрируются по горизонтали.
- **CLI**: Сравнение версий фреймворка происходит по `major.minor` (0.15.3 ≡ 0.15). Убран ложный warning при hot-build.
- **CLI**: Удалён устаревший debug println при запуске `light dev`.

## [0.15.4] - 2026-11-08

### Fixed

- **`light init`**: `src/main.rs` теперь использует
  `light::run_with_config("light.config.json", App::new())`
  вместо `light::run(App::new())`. DevTools запускаться
  корректно при `light dev` (профиль `dev` в `light.config.json`
  включает devtools на порту 9229).
- **`light dev` auto-invalidation**: версия фреймворка ищется
  не только в `[workspace.package].version`, но и в
  `[dependencies] light = "0.15"` (обёрточный крейт) или
  `[dependencies] light-fw-core = "0.15"`. Проекты, созданные
  `light init` (не workspace), теперь проходят auto-invalidation
  при смене версии.
- **Layout h1 centering**: заголовки `h1`–`h5` больше не
  растягиваются на 100% по ширине родителя (`align-items != Start`).
  Остаются авто-размера (max-content); текст внутри центрируется
  через `justify-content="center"`. `<div align-items="center">`
  + `<h1>` → заголовок по центру.

## [0.15.3] - 2026-11-08

### Fixed

- **`light dev` без positional**: auto-detect package из cwd
  (`Cargo.toml` вверх по дереву или `cargo metadata`).
  Больше не требует явного `light dev <name>`.
- **`light dev` feature path**: `--features light/dev-mode`
  (crate-qualified), работает без `[features] dev-mode` в
  Cargo.toml пользователя.
- **`light init`**: генерирует template-based skeleton
  (`templates/app.html`, `#[template]` + `#[proxy]`,
  `[features] dev-mode = ["light/dev-mode"]` в Cargo.toml).
- **Layout centering**: `align-items != Start` больше не
  stretch'ит child по cross-оси — align pass центрирует
  auto-sized child. `<div align-items="center">` центрирует
  потомков по горизонтали (Column) / вертикали (Row).
- **Debug eprintlns**: `[save]`, `[moved]`, `[apply]`,
  `runtime-templates DISABLED` — только под
  `#[cfg(feature = "devtools")]`. В `cargo run` без devtools —
  тишина.
- Удалён устаревший debug println "light dev: запускаю ...".

## [0.15.2] - 2026-11-08

### Fixed

- `light init` записывает в новый `Cargo.toml` диапазон версий
  `light = "0.15"` (minor), а не привязку к yanked-патчу `light = "0.15.0"`.

## [0.15.1] - 2026-11-07

### Fixed

- Регрессия 0.15.0: все примеры и приложения на `light = "0.15"` не
  компилировались с дефолтными фичами. Причин было несколько:
  - `Component::inspect_state` / `inject_state` были за `#[cfg(devtools)]`
    в трейте, но макрос `#[template]` генерировал реализацию без cfg →
    «method is not a member of trait». Методы теперь в трейте всегда.
  - `serde` и `serde_json` были опциональными зависимостями
    (`dep:serde`, `dep:serde_json`), привязанными к фичам `window` /
    `devtools` / `runtime-templates`. Сгенерированный код ссылается на
    `::light::serde` и `::light::serde_json` в любом наборе фич. Зависимости
    теперь неопциональные, реэкспорт без cfg.
  - `VElement::to_json` был за `#[cfg(devtools)]`; код макроса требует его
    всегда. Теперь доступен без фичи.
  - `#[proxy]`: док-комментарии на полях ломали сборку
    «unknown field attribute #doc» — теперь пропускаются.
  - Дискриминатор формы вызова обработчика в `event_branches`:
    `show_tab('overview')` (явные аргументы) и `Dom::…` (выражения)
    генерировались как метод-ссылка → E0618/E0615. Теперь полновесный вызов
    определяется по непустым аргументам или `::`.
  - `handler_call` не инжектнул аргумент события для безаргументных
    имён: `@mousedown="down"` давал `self.down;` (E0615). Теперь
    `self.down(*__button)` и т.п.
  - `eval_field`: v-for переменные (`task in tasks`) ошибочно считались
    методами → `self.task()` (E0599). Добавлен `collect_v_for_items` —
    имена циклов исключаются из веток оценки.
- `invoke_arms` (runtime `invoke_handler`): всегда `#call(); true` —
  простые имена методов, проверенные `is_plain_click_handler`.
- CI: новый джоб `build-default` собирает примеры без `--all-features`
  (ловит повторение регрессии). `CARGO_BUILD_JOBS=1` на Windows (D8050
  ring/reqwest).
- `scripts/check-features.ps1`: добавлена сборка примеров с дефолтными
  фичами; `$env:CARGO_BUILD_JOBS = "1"`.
- Drift позиции окна при minimize + hot-swap: `flush_geometry` читал
  `outer_position()` (WM-наблюдаемую, с frame-offset коррекцией), и следующий
  swap применял сдвинутую координату (+26 px за swap). Теперь сохраняется
  `last_applied_geometry` (desired), не observed. Drift = 0 за 5 свопов.
- `WindowState.last_applied_geometry` — источник истины для save; обновляется
  при `Moved`/`Resized` (вне restore) и при apply restore.
- TCP-command `SAVE_ALL`: перед kill старого процесса supervisor шлёт
  `SAVE_ALL\n` через 9229, ждёт `ok` до 500 ms — graceful save state+geometry
  без debounce. При таймауте — fallback TerminateProcess.

### Notes

- Ring D8050 (MSVC command-line overflow): `CARGO_BUILD_JOBS=1` рекомендован
  для Windows (см. AGENTS.md).
- 2 dashboard avatar-теста падают локально (`PermissionDenied` в
  `std::env::temp_dir()` под sandbox), проходят в CI.

## [0.15.0] - 2026-11-06

### Added

- `UserEvent::DeferredMinimize { window_id }` — публичный вариант enum для
  отложенной минимизации окна после первого render (решает пустой taskbar-
  thumbnail при spawn minimized). **Breaking для `match`:** `UserEvent` не
  `#[non_exhaustive]` — добавьте `_ => {}` в exhaustive matches.
- `WindowGeometry { minimized: bool }` — сохранение свёрнутости в
  `.light/window.json`, применение после первого кадра при swap.
- Env vars для унификации путей в supervisor:
  `LIGHT_STATE_FILE`, `LIGHT_WINDOW_FILE`, `LIGHT_RESUME_FROM_SWAP`,
  `LIGHT_SWAP`. Раньше пути собирались по-разному в dev и window crate.

### Changed

- `#[transient]` удалён; computed-значения теперь — методы `impl App`,
  пересчитываются при каждом render, state — поля struct, сохраняются в
  `.light/state.json`. `inspect_state` / `inject_state` макрос генерирует для
  всех полей, а не только transient.
- `light dev`: geometry применяется только при swap (`LIGHT_RESUME_FROM_SWAP=1`),
  при user close — state+window удаляются supervisor'ом; `pending_swap`
  защищает файлы от удаления при rebuild.
- `light dev`: `.rs` swap сбрасывает state по умолчанию; флаг
  `--preserve-state` сохраняет.
- Версии всех крейтов воркспейса и межкрейтовых зависимостей — `0.15.0`.

### Fixed

- Кнопка `Auto` ширины игнорирует `forced_w`, использует `max-content` с
  учётом padding (3 коммита: 34d4b83, a4b8128, afbb52c — уже на origin/master).
- Кириллица/пробелы отображались как □: `glyph_for` фильтрует basic chars
  через primary font (Segoe UI), emoji fallback — только для не-basic codepoints.
  Emoji шрифт: `seguiemj.ttf` (не `segoeuiemoji.ttf`).
- `parse_align_items` не поддерживал `center`.
- `eval_field` не генерировал ветки для методов — computed пересчитываются
  корректно.
- Supervisor не удалял `.light/` при user close (X) из-за смешения
  `pending_swap` / user close.
- Унифицирован `LIGHT_WINDOW_FILE` между `light-dev` и `light-window` (fix8):
  ранее geometry читалась по разным путям.
- `is_garbage()` фильтрует координаты `(-32000, -32000)` (свёрнутые окна).

### Notes

Web UI DevTools (`light-devtools serve`, Axum + WS-прокси к 9229) перенесён
в **0.16.0** — не входит в этот релиз.

## [0.14.0] - 2026-11-04

### Added

- `light dev`: Hot Reload для HTML-шаблонов (RELOAD_TEMPLATE без пересборки) и
  исходников `.rs` (пересборка + swap бинарника с сохранением состояния через
  `SAVE_STATE`). Наблюдатель на PollWatcher (500ms), debounce (HTML 100ms /
  .rs 500ms), hash-dedup notify-событий. Флаг `--verbose` для подробных логов.
- `#[default(expr)]` в макросе `#[proxy]`: значение по умолчанию для поля
  реактивного struct, задаётся выражением (не только `Default::default()`).
- DevTools TCP-сервер (127.0.0.1:9229): JSON-снимок UI (`SNAPSHOT`), управление
  кликами (`CLICK <key>`), `PING`, `QUIT`.
- `light.config.json` с профилями `dev`/`prod`; `run_with_config()`.
- Пример `examples/devtools-demo` с демонстрацией DevTools и TCP-клиента.

### Changed

- `light dev`: убраны verbose-логи (hash-dedup, debounce, notify events) из
  основного вывода; доступны через `--verbose`.
- Версии всех крейтов воркспейса подняты до `0.14.0`.

## [0.13.0] - 2026-11-01

### Added

- DevTools: TCP-сервер на 127.0.0.1:9229, к которому может подключиться
  IDE-плагин или внешний инспектор.
- JSON-снимок состояния: `DevToolsSnapshot` с полями `window_token`,
  `vdom`, `state`, `layout` (сериализация VDOM и реактивных свойств
  через `serde` + `serde_json`).
- Протокол управления: `SNAPSHOT`, `PING`, `CLICK <key>`, `QUIT`.
  Клик из TCP-клиента вызывает `dispatch` в UI-потоке через
  `EventLoopProxy` (wake-up), с ответом `ok:true/false`.
- Атрибут `key` в шаблонах — статическая адресация узла для
  DevTools-кликов. Экспортируется в JSON-снимке VDOM.
- `light.config.json` с профилями `dev`/`prod`.
- `run_with_config(path, app)`: читает JSON-конфиг, включает DevTools
  на указанном порту, если фича `devtools` активна.
- `.cargo/config.toml` с алиасами `cargo dev` / `cargo prod`.
  `light init` создаёт оба файла автоматически.
- Пример `examples/devtools-demo` с демонстрацией TCP-клиента.

### Changed

- `Component: Any` supertrait + метод `as_any_mut` для downcast-а
  при асинхронных обновлениях (из 0.13-A).
- `run_with_config` доступна только под `cfg(feature = "window")`;
  внутренний блок DevTools — под `cfg(feature = "devtools")`.

### Fixed

- `inspect_state` в макросе `#[template]` теперь сериализует примитивы
  через геттеры (`u32`, `String`, `bool`, `f64`), сложные типы — как
  `null` (без паники).
- DevTools в release-сборке не стартует (контракт `cargo run` без
  фич vs `cargo dev`).
- Защита от `unused import` при сборке без `a11y-winit`.

## [0.12.0] - 2026-10-31

### Added

- Управление фоновыми задачами: `TaskContext` и `TaskHandle::abort()`
  для кооперативной отмены. `spawn` теперь принимает замыкание с
  `TaskContext`.
- Мультиоконный таргетинг: `post_update_to` для адресного обновления
  конкретного окна по `WindowToken`. Добавлена функция
  `current_window_token()`.
- Поддержка `async`/`await`: фича `async-await` и функция
  `spawn_async`, работающая без привязки к внешним рантаймам
  (через `futures`). Добавлена зависимость `futures-timer` для
  асинхронных задержек.
- Пример `examples/multi-window`, демонстрирующий независимые
  фоновые задачи в разных окнах.

### Fixed

- Исправлено зависание UI при использовании асинхронных задержек
  (убран busy-wait).
- Исправлена выдача `current_window_token()` для корневого окна.
- Починены тесты `light-cli`, которые падали из-за хардкода
  версий при обновлении мажорной версии.

## [0.11.0] - 2026-10-27

### Added

- Асинхронный рантайм: приложение теперь работает с полноценным асинхронным
  рантаймом. Обработчики событий и таймеры запускаются как async-задачи и не
  блокируют отрисовку; длительные фоновые задачи (сеть, I/O) выполняются
  параллельно с UI.
- `Task` — тип для запуска и отмены фоновых задач. Задачи живут внутри
  приложения, корректно отменяются при завершении работы и не теряют
  сообщения при переотрисовке.
- Таймеры (`spawn_later` / периодические) переписаны на асинхронный рантайм:
  они не блокируют цикл отрисовки и не накапливают задержку при длительных
  обработчиках.
- Публичный API для отправки сообщений и управления задачами из обработчиков
  и из самих асинхронных задач.

### Fixed

- Устранена потеря сообщений при переотрисовке: асинхронная задача, запущенная
  в обработчике, больше не «отваливается» после того, как элемент перерисован
  и обработчик заменён на новый.
- Таймеры не накапливают задержку: периодические таймеры считаются от момента
  срабатывания, а не от запланированного момента, поэтому длительные
  обработчики больше не сдвигают ритм.
- Устранено блокирование отрисовки в обработчиках: длительная работа в
  обработчике события больше не останавливает цикл отрисовки на всё время
  выполнения.
- `light publish` теперь корректно упаковывает воркспейс: при сборке dry-run
  все 8 крейтов пакуются, а их версии совпадают с версией воркспейса.

## [0.10.3] - 2026-10-23

### Fixed

- Устранён «фантомный» скроллбар: при переключении на вкладку, где контент
  помещается без прокрутки, полоса прокрутки больше не остаётся на экране.
  Область старой полосы теперь всегда попадает в damage-регионы, а отрисовка
  закрашивает её фоном контейнера (строгая проверка `scroll_height > client_height`).
- Сброс прокрутки: когда контент перестаёт прокручиваться, сохранённое
  `scroll_offset` удаляется, поэтому после возврата большого контента он не
  открывается наполовину прокрученным в пустоту.

## [0.10.2] - 2026-10-23

### Added

- Скроллбар теперь интерактивен: ползунок можно перетаскивать мышью, а клик по
  дорожке перелистывает содержимое на страницу (вверх или вниз в зависимости от
  положения клика относительно ползунка).

### Fixed

- `examples/dashboard`: левая панель зафиксирована по ширине (`240px`,
  `flex-shrink="0"`) и больше не сужается/расширяется от содержимого вкладок.
  Имя профиля и подпись «Product design» получили `white-space="nowrap"` и
  обрезаются с многоточием.
- `examples/dashboard`: имя профиля валидируется при сохранении (от 3 до 20
  символов). Короткое или длинное имя блокирует кнопку «Сохранить» и показывает
  красную подсказку под полем.
- `examples/dashboard`: аватар ограничен 100 КБ и размером 512×512. Слишком
  большой файл или превышение разрешения показывает ошибку под аватаркой, без
  замены текущего изображения.

## [0.10.1] - 2026-10-23

### Fixed

- Устранён регресс раскладки: scroll-контейнер больше не перекрывает `<titlebar>`
  при нехватке места — titlebar получил нулевой `flex-shrink`.
- Устранён лаг при переключении вкладок в `examples/dashboard`:

  - перерисовка при наведении ограничена областью старой и новой кнопки под
    курсором вместо всего окна;
  - пересекающиеся повреждённые области объединяются до отрисовки, чтобы не
    рисовать одно и то же дерево несколько раз за кадр;
  - непрозрачные заливки пишутся как строки пикселей без побуквенного
    alpha-смешивания;
  - измерения текста кэшируются (в рамках раскладки, а также посимвольные
    advance/высоты строк у шрифта), чтобы ускорить повторный layout.

## [0.10.0] - 2026-10-23

### Added

- Перенос текста по словам по умолчанию для текстовых узлов; атрибут
  `white-space="nowrap"` для однострочного текста с обрезкой через `…`.
- `flex-shrink` по умолчанию `1` (как в CSS) и минимальный размер `0` для
  flex-элементов. Дети scroll-контейнеров не сжимаются, чтобы не ломать
  прокрутку.
- Runtime-изображения: `ImageData` загружает и проверяет PNG во время
  выполнения, а `<image :src="...">` с резервным статическим `src="..."`.
- Cargo-фича `file-dialog` и обёртка `light::file_dialog::pick_image_file()`
  поверх `rfd` для нативного диалога выбора файла.

### Changed

- `examples/dashboard`: имя профиля стало текстом с карандашом `✎`; модалка
  профиля получила крупный аватар, выбор PNG по нажатию на аватар (до 2 МБ,
  не больше 1024×1024). Имя переносится по словам и не вылезает за карточку.
- Карточка «Открытые задачи» открывает список всех задач с кнопкой «Назад».

## [0.9.1] - 2026-10-22

### Fixed

- `examples/dashboard`: основная область ограничена высотой окна, поэтому
  вертикальная полоса прокрутки видна, а содержимое действительно
  прокручивается. Навигация sidebar прокручивается отдельно, профиль закреплён
  внизу и не уходит за экран.
- Профиль dashboard: имя показывается текстом с кнопкой-карандашом; изменение
  имени и аватарки перенесено в модальное окно.

### Changed

- Версии всех крейтов воркспейса подняты до `0.9.1`.

## [0.9.0] - 2026-10-22

### Added

- `overflow`/`overflow-x`/`overflow-y` (`visible`/`hidden`/`auto`/`scroll`):
  обрезка содержимого, вычисление `scroll_width`/`scroll_height`, прокрутка
  колесом мыши/трекпадом, полосы прокрутки и учёт обрезки в hit-test.
- `position="absolute"`: элемент выводится из потока, а координаты и
  `position-x`/`position-y` считаются от content box родителя. Подходит для
  модальных оверлеев и всплывающих панелей.
- Кэш растрированных глифов: повторная отрисовка текста (смена вкладок,
  hover) переиспользует coverage-битмапы вместо повторного outline-рендера.

### Fixed

- Растяжение по cross-оси: дети `Row`/`<titlebar>` с `height="auto"` растягиваются
  по высоте самого высокого соседа даже при отрицательном свободном месте.
- Дочерние окна (модалки) центрируются относительно родительского окна.

### Changed

- Пример `examples/dashboard`: модалка создания задачи стала встроенным
  оверлеем, добавление задачи обновляет счётчик, список событий и график;
  профиль позволяет редактировать имя и переключать аватар; контент
  прокручивается.
- `Style` дополнен полями `position`, `overflow_x`, `overflow_y`;
  `PlacedNode` — метаданными прокрутки и `clip_rect`.
- Версии всех крейтов воркспейса подняты до `0.9.0`.

## [0.8.0] - 2026-10-22

### Added

- Фича `image-support`: элемент `<image src="..." alt="...">` для PNG.
  Изображение читается на этапе компиляции и встраивается в бинарник через
  `include_bytes!`, размеры берутся из IHDR. При задании одной стороны вторая
  вычисляется с сохранением пропорций; `alt` попадает в дерево доступности.
  Декодированные пиксели кэшируются по `src`, отрисовка — nearest-neighbor с
  учётом альфы.
- Атрибут `icon` у `<window>`: PNG-иконка окна, встроенная в бинарник. Без
  атрибута используется встроенная иконка Light; при ошибке декодирования
  также происходит возврат к ней.
- `Component::open_modal()` — открытие модального окна из обработчика шаблона.
- Пример `examples/dashboard`: dashboard с изображениями, вкладками, прогрессом
  проектов и модальным окном создания задачи.
- Опциональная зависимость `png` (0.17) для декодирования изображений.

### Fixed

- Раскладка текста: `measure` учитывает только `ascent - descent`, а базовая
  линия в `draw_text` ставится на `y + ascent`; текст больше не смещается вниз
  из-за line-gap шрифта. Исправлено центрирование и выравнивание по нижнему
  краю в кнопках, заголовках и текстовых полях.

### Changed

- `NodeKind` дополнен вариантом `Image` (под фичей `image-support`); сравнение
  узлов при diff учитывает `src`, `data` и `alt`.
- Версии всех крейтов воркспейса подняты до `0.8.0`.

## [0.7.0] - 2026-10-21

### Added

- `flex-grow`, `flex-shrink` и сокращение `flex` в шаблонах и
  `Style::flex_grow`/`Style::flex_shrink`: свободное место и переполнение
  распределяются по main-оси `Column`/`Row` с учётом весов.
- `Component::close()`, `Component::minimize()` и
  `Component::toggle_maximize()` — обработчики для кнопок кастомного titlebar:
  `@click="close()"` и т. п.
- Бенчмарки Criterion для VDOM diff, раскладки, прямоугольников и текста;
  [docs/BENCHMARKS.md](docs/BENCHMARKS.md) с методикой и результатами.
- Раздел Showcase в README со скриншотами примеров.

### Changed

- Примеры counter, todo и calculator получили кнопки сворачивания/закрытия,
  вертикальное центрирование заголовка и `resizable="false"`.
- Кнопочная сетка калькулятора заполняет свободную высоту окна, а строка ввода
  todo растягивается на доступную ширину без переполнения.
- Публичные крейты включают `#![deny(missing_docs)]`; документированы
  недостающие элементы, исправлены broken intra-doc links, `cargo doc` проходит
  без предупреждений.
- Встроенный реестр CLI и примеры манифестов обновлены до `0.7.0`/`^0.7`.

## [0.6.1] - 2026-10-21

### Fixed

- `light publish` больше не падает, если `cargo publish` сообщает, что версия
  уже есть в git-индексе crates.io (`already exists on crates.io index`,
  `already uploaded`). Такой крейт помечается как пропущенный, публикация
  остальных продолжается, а итоговый счётчик учитывает его как завершённый.

## [0.6.0] - 2026-10-20

### Added

- `light init --template counter|todo|calculator`: готовые приложения
  встраиваются в CLI через `include_str!` и копируются в новый проект вместе
  с HTML-шаблонами.
- Каталог `examples/` с showcase-приложениями counter, todo и calculator.

### Fixed

- Парсер `light-fw-html` больше не паникует на многобайтовых символах в начале
  и конце текстовых узлов.

## [0.5.0] - 2026-10-20

### Added

- `light add` поддерживает сторонние компоненты `light-fw-*`, отсутствующие во
  встроенном реестре: версия разрешается через crates.io, а `--features`
  передаёт фичи самого крейта. Флаг `--with` у `light init` подключает
  компоненты и нужные фичи мета-крейта.
- `light search <запрос>` ищет компоненты на crates.io и выводит таблицу
  «имя / версия / описание / ссылка»; показываются только `light-fw-*` и
  крейты с упоминанием Light в описании.
- `light publish` распознаёт rate limit crates.io (HTTP 429) и завершается с
  понятным сообщением без бесполезных ретраев.
- [docs/EXTERNAL_COMPONENTS.md](docs/EXTERNAL_COMPONENTS.md) — гайд по
  созданию и публикации сторонних компонентов.

### Changed

- Фреймворк переименован в Light. Мета-крейт называется `light`, компоненты
  имеют префикс `light-fw-`.

### Fixed

- `light publish` пропускает уже опубликованные крейты с логом
  `skipped (already published)` и продолжает публикацию остальных, вместо
  завершения с фатальной ошибкой.

## [0.4.0] - 2026-10-20

### Added

- Абстракция бэкенда рендеринга `RendererBackend`: программная растеризация
  отделена от показа кадра. `pixels`/`wgpu`/`naga` вынесены в `WgpuBackend`
  под фичей `wgpu-backend`; без графического бэкенда используется
  бэкенд-заглушка, а `cargo check --no-default-features` проходит без
  `wgpu`/`naga`.
- Бэкенд `SoftbufferBackend` под фичей `softbuffer-backend`: готовый
  RGBA-кадр показывается через `softbuffer` (формат `0x00RRGGBB`), без
  `wgpu`/`naga`. Фича `softbuffer-backend` поддерживает `light` и
  `light-fw-core`, а демо получило отдельные `softbuffer`/`wgpu`/`full-wgpu`
  для сборки обоих вариантов.

### Changed

- Набор по умолчанию (`light`, `light-fw-core`, `light-demo`) использует
  `softbuffer-backend` вместо `wgpu-backend`. Release-сборка демо уменьшилась
  с 7.86 MB до 1.70 MB (−6.16 MB, −78%). Если включены обе фичи, окно
  выбирает `softbuffer`.

## [0.3.0] - 2026-10-20

### Added

- `docs/COMPONENT_AUTHORING.md` — практическое руководство по созданию
  и публикации компонентов Light.
- Корневой `README.md` с кратким описанием, быстрым стартом и списком крейтов.
- Лицензии `LICENSE-MIT` и `LICENSE-APACHE` (двойное лицензирование MIT/Apache-2.0);
  копии добавлены в каталоги публикуемых крейтов, чтобы попадать в `.crate`.
- Метаданные crates.io для публикуемых крейтов: `description`, `license`,
  `repository` и `readme`.
- Команда `light publish [крейт]`: публикует крейты воркспейса в crates.io в
  топологическом порядке (граф строится из `cargo metadata`), пропуская
  `publish = false`. Pre-flight гейты (`cargo build`/`test`/`clippy`/`fmt`,
  строгая проверка шаблонов, валидация `[package.metadata.light]`, сверка версий
  внутренних зависимостей и проверка «уже опубликовано» через crates.io API и
  git-теги), ретраи на устаревание индекса crates.io с экспоненциальной задержкой,
  интерактивное подтверждение и флаги `--dry-run` (упаковка через
  `cargo package --list` без сети и без публикации), `--yes`, `--allow-dirty`,
  `--token`, `--verify`/`--no-verify`, `--skip-gates`, `--only`.
- Команда `light init <имя>`: создаёт скелет нового проекта Light — `Cargo.toml`
  с зависимостью `light`, самодостаточный `src/main.rs` (окно с «Hello, Light!»),
  `.gitignore` и `light.lock`. Каталог задаётся позиционно (`./<имя>`) или флагом
  `--path` (имя крейта при этом остаётся позиционным). Флаг `--minimal` создаёт
  только `Cargo.toml` и `src/main.rs`. Ошибки, если каталог не пуст или `cargo`
  не найден в `PATH`.

### Fixed

- `light add`/`light remove` сохраняют форматирование `Cargo.toml`: соседние
  `dep:`-элементы многострочных фич больше не склеиваются на одной строке, а
  комментарии не дублируются и не теряются. `add` + `remove` дают
  byte-perfect roundtrip.

## [0.2.0] - 2026-10-17

### Added

- Доступность (a11y) на базе AccessKit: сопоставление ролей, `aria-*`-атрибуты и построение дерева доступности (`light::a11y`).
- Интеграция с `accesskit_winit`: адаптер окна, отправка `TreeUpdate` при перерисовке и обработка `ActionRequest` от диктора.
- Управление фокусом и клавиатурная навигация: `Tab`/`Shift+Tab`, активация `Enter`/`Space`.
- Видимое кольцо фокуса у сфокусированного узла (`#4A90D9`, 2px) и программное управление фокусом: `focus(key)`, `blur()`, `focused_key()`.
- Примеры `a11y_form` и `a11y_dialog` (`cargo run --example …`).
- Фича `a11y-winit` (включена по умолчанию вместе с `window` и `a11y`; включает подсистемы `a11y-live` и `a11y-keyboard`).
- Проверка статического `tabindex` на этапе компиляции: нечисловое значение — ошибка сборки (динамический `:tabindex` проверяется во время выполнения).
- Курсоры мыши: автоматический выбор по роли узла (ссылки и элементы управления — `pointer`, поля ввода — `text`, отключённые — `not-allowed`, остальные — `default`), переопределение атрибутом `cursor`/`:cursor` и всплытие к ближайшему подходящему родителю (`light::vdom::Cursor`, `light::window::resolve_cursor`).
- Проверка статического `cursor` на этапе компиляции: неизвестное имя — ошибка сборки (динамический `:cursor` проверяется во время выполнения).
- Режим `--dump-a11y` в примерах `a11y_form` и `a11y_dialog`: печатает дерево доступности в JSON.
- Атрибут `z` (и динамический `:z`) задаёт порядок отрисовки и попадания среди соседей: больший `z` рисуется поверх и первым перехватывает события. При равных `z` сохраняется порядок в разметке. `z` не влияет на раскладку и действует локально для родителя.
- Построчные отступы `padding-top`/`padding-right`/`padding-bottom`/`padding-left` и `margin-top`/`margin-right`/`margin-bottom`/`margin-left`: переопределяют соответствующую сторону базовых `padding`/`margin`. Тип отступов — `light::vdom::Edges` (`Style::padding`/`Style::margin`), а `Style::inset()` теперь возвращает отступы по сторонам.
- Выравнивание **содержимого** контейнера: `justify-content` (main-ось) и `align-items` (cross-ось) со значениями `start`/`center`/`end`. `Column`/`<window>` — main по вертикали, `Row`/`<titlebar>` — по горизонтали. `position-x`/`position-y` конкретного ребёнка переопределяет `align-items` родителя (поля `Style::justify_content`, `Style::align_items`).
- Динамические привязки `:attr` для **всех** атрибутов: значения стилей (`:width`, `:height`, `:min-*`/`:max-*`, `:position-x`/`:position-y`, `:position-offset-*`, `:justify-content`, `:align-items`, `:padding`, `:margin`, `:border-size`, `:font-size`, `:background`, `:font-color`, `:border-color`, `:required`, `:required-indicator`) и типов узлов (`:type` у `<button>`, `:placeholder`/`:textarea`/`:resize` у полей, `:value` у `<radio>` и `<option>`) разбираются во время выполнения по тем же правилам, что и статические, и имеют приоритет над одноимённым статическим атрибутом. Новые публичные парсеры: `light::vdom::parse_size_or_auto`, `parse_offset`, `parse_align_x`/`parse_align_y`, `parse_justify`/`parse_align_items`, `parse_px`, `parse_color`, `parse_bool`, `parse_required_indicator`, `parse_button_type`, `parse_resize`.
- `diff` учитывает изменение атрибутов узла (`VElement::attrs`) и полей `NodeKind` без отдельной операции (`Radio::value`, `TextField::multiline`/`resize`): такой узел помечается изменившимся и перерисовывается.
- Гранулярные Cargo-фичи: код неиспользуемых элементов и подсистем вырезается из бинарника. Набор по умолчанию — `elements-basic`, `window`, `a11y-winit`; остальные возможности (элементы форм, `align-content`, `z-order`, `cursor-theming`, `offset-position`, `dynamic-attrs`, `required-fields`, `validation`, `min-max-size`, `window-*`, `a11y-*`, `include`) включаются явно. Сетка фич описана в [docs/DESIGN_PRINCIPLES.md](docs/DESIGN_PRINCIPLES.md) и [docs/guide.md](docs/guide.md).
- Понятная ошибка компиляции при использовании выключенного элемента: `<password>`/`<checkbox>`/`<radio>`/`<select>` без соответствующей фичи больше не превращаются в «неизвестный элемент» — макрос `#[template]` называет нужную фичу и подсказывает, как её включить.
- CLI `light` (`crates/light-cli`, ядро — `crates/light-cli-core`) с командами `check` и `suggest`: статически сканирует `*.html`-шаблоны проекта, сопоставляет использованные теги/атрибуты/директивы со встроенным реестром компонентов и показывает отсутствующие и неиспользуемые компоненты. Вывод в формате `text`/`json`, флаг `--strict` для строгого кода возврата; только чтение, без запуска Cargo. Компилятор шаблонов вынесен в отдельный крейт `light-fw-html`.
- CLI: `light doctor`, `light add`, `light remove`, `light update`, `light lock`, `light vendor`.
- `light.lock` for reproducible builds.
- Backups and automatic rollback for all CLI mutations.
- Workspace-component detection: `light add` uses local path for workspace members.
- Команда `light doctor [путь]` (`crates/light-cli`, ядро — `light-fw-cli-core`): проверяет версию `cargo`, доступность crates.io (при включённой фиче `network`), установленные компоненты и их совместимость с версией ядра. Вывод в формате `text`/`json`, флаг `--offline`; код возврата `1` при ошибках.
- Команда `light add <компонент> [путь]`: добавляет зависимость компонента в `Cargo.toml`, включает соответствующую фичу (имя компонента без префикса `light-`, переопределяется `--feature`), обновляет `light.lock` и проверяет сборку через `cargo check`. Команда `light remove <компонент> [путь]` удаляет зависимость и вычищает связанную фичу. Список устанавливаемых зависимостей и фич выводится в виде плана.
- Команда `light update [компонент] [путь]`: обновляет установленные компоненты до актуальных версий (для локальных — версия определяется крейтом, для crates.io — встроенным реестром), применяя изменения через `toml_edit` и фиксируя их в `light.lock`.
- Команда `light lock [путь]`: создаёт или обновляет `light.lock` (точные версии и источник компонентов, версия ядра), печатает разницу с текущим состоянием и поддерживает `--dry-run`.
- Команда `light vendor [путь]`: копирует исходники локальных компонентов в `vendor/` (исключая `target/` и `.git/`), чтобы проект собирался без сети и без соседних репозиториев. Компоненты, доступные только на crates.io, помечаются как пропущенные.
- Общие для изменяющих команд возможности: `--dry-run` (показать план), `--yes` (без вопросов), `--offline` (только workspace/vendor, без сети), `--no-verify` (не запускать `cargo check`). Источник компонента выбирается в порядке workspace → vendor → crates.io.
- Резервное копирование и откат: перед изменением `Cargo.toml`/`light.lock` снимок сохраняется в `.light/backup/`, а при неудачном `cargo check` файлы восстанавливаются (включая удаление появившихся файлов).
- Ядро `light-fw-cli-core` расширено модулями: `process` (запуск внешних команд и разбор версии), `cargo` (обёртки `cargo add`/`remove`/`check`), `manifest`/`edit` (чтение и правка `Cargo.toml` через `toml_edit`), `doctor`, `fetch` (разрешение источника компонента), `backup`, `lockfile` (создание/диф `light.lock`), `add`/`remove`/`update`/`vendor`. Сетевой доступ (`reqwest`) подключается фичей `network` (у `light-fw-cli` включена).
- Тесты `light-fw-cli-core` (модульные, с `MockRunner`) и интеграционные тесты `light-fw-cli` на временных копиях фикстур (`tests/fixtures/`).
- Атрибут `required` для `<text>`/`<password>`/`<textarea>`/`<checkbox>`/`<select>` и групп `<radio>`; настраиваемый индикатор `required-indicator` (`*`, `none` или цвет).
- Пользовательские проверки: `:validator="метод"` у поля (`fn(&self, value: &str) -> Result<(), String>`) и `@validate="метод"` у формы (`fn(&self) -> Result<(), Vec<(String, String)>>`).
- Атрибут `type` у `<button>`: `submit` (по умолчанию), `button`, `reset`.
- Модуль `light::validation`: `validate_required`, `validate_form`, `find_submit_button`, `ValidationResult`, `FieldError`, `form_ancestor`.
- Показ ошибок: красная рамка и `aria-description` у невалидных полей, фокус на первом невалидном поле, озвучивание сообщения диктором; ошибка снимается при изменении значения.
- Отправка формы клавишей `Enter` из однострочного поля (`<text>`/`<password>`) внутри `role="form"`: срабатывает первая включённая кнопка `type="submit"`.
- Новые поля `Style`: `required`, `invalid`, `required_indicator`; новое поле `NodeKind::Button`: `button_type`. Стили учитываются в `diff`, поэтому смена валидности перерисовывает узел.
- Тесты `tests/validation.rs`, `tests/events.rs`, `tests/form_submit.rs` и проверки доступности `required`/`invalid`/`aria-description` в `tests/a11y_tree.rs`.

### Fixed

- Заданный `padding` у `<button>` переопределяет встроенные отступы кнопки (14/9), а не добавляется к ним: `padding="0"` больше не оставляет скрытых внутренних отступов.
- Центрирование содержимого `<button>` больше не сдвигает детей по вертикали на горизонтальный отступ: контентная область кнопки учитывает встроенные отступы по каждой оси отдельно (9px по вертикали, а не 14px).
- Литерал `Style` в макросе `#[template]` больше не ломает сборку при добавлении новых полей в `Style`: недостающие поля берутся из `Default::default()`.
- Проценты (`width="100%"` и т. п.) у детей контейнера без явного размера больше не схлопываются в нулевую ширину: контейнер растягивается по `cross`-оси потока и служит базой для процентов. Из-за схлопывания в `0` кнопка с `width="%"` имела нулевую площадь и не нажималась.
- Проценты в `width`/`height`/`min-*`/`max-*` пересчитываются при изменении размера окна: раскладка строится заново против нового размера viewport, пересчёт идёт каскадно по всему поддереву.
- `TreeUpdate.focus` теперь указывает на узел с наименьшим положительным `tabindex`, если явный фокус не задан (иначе — первый tabbable в DOM-порядке, а при их отсутствии — корень).
- `placeholder` текстового поля используется как доступное имя (`label`), если не задан `aria-label`/`aria-labelledby`.
- Контейнеры больше не получают `label`, собранный из текста потомков: имя выводится из содержимого только для семантических ролей (`Button`, `Label`, `Link`, `Heading`, `CheckBox`, `RadioButton`, `MenuItem`).
- Отключённые узлы (`disabled`/`aria-disabled`) не получают события: клик по ним не вызывает `@click` и не всплывает к родителям, а курсор над ними — `not-allowed`.
- Клавиатурная активация (`Enter`/`Space`) отключённого узла игнорируется; узел, ставший отключённым в фокусе, уступает фокус следующему tabbable-элементу.
- Compile-time gates for opt-in elements now show helpful error messages.
- `light doctor` correctly detects `light-fw-core` version in workspace projects.
- `light add` is idempotent for already-installed components (exit 0).
- `light remove` updates `light.lock` and does not drop unrelated empty features.
- `light vendor --path` flag now parses correctly.

### Changed

- Монолит разбит на ядро и компоненты: код переехал в новый крейт `light-fw-core` (vdom, реактивность, раскладка, paint, окно, доступность), а крейт `light` стал тонкой мета-обёрткой, которая реэкспортирует ядро, макросы и подключённые компоненты. Добавлены компоненты `light-fw-element-form` (элементы `<checkbox>`/`<radio>`/`<select>`/`<option>`) и `light-fw-behavior-validation` (`required`, `:validator`, `@validate`); фичи `light/elements-form` и `light/validation` тянут соответствующие компоненты. Текстовые поля (`<text>`, `<password>`, `<textarea>`) входят в ядро. Публичный API сохранён: `use light::prelude::*;` и `#[template]`/`#[proxy]` работают без изменений.
- Встроенный реестр CLI приведён к новой структуре крейтов: удалён `light-element-text` (текстовые поля — это ядро), версии компонентов — `0.2`, требование к ядру — `^0.2`.
- `<button>` стал контейнером: подпись собирается из содержимого детей (голый текст и вложенные элементы), выкладывается по горизонтали и центрируется внутри кнопки по обеим осям. Поле `NodeKind::Button::label` удалено; обновление подписи идёт через обычный дифф детей (`Op::SetContent`). Вертикальная компоновка содержимого задаётся вложенным `<div direction="vertical">`.
- `position-x`/`position-y` принимают значение `center` (выравнивание по центру контентной области родителя).
- Позиционирование и размеры-проценты отсчитываются от **контентной области родителя** (границы минус `padding` и рамка), а не от окна: `position-x`/`position-y`, `position-offset-x`/`position-offset-y` и проценты в `width`/`height`/`min-*`/`max-*`. База берётся от итогового размера родителя. В вертикальном потоке (`direction="vertical"`, `<window>`) контейнер без явного `width` растягивается на доступную ширину, в горизонтальном (`direction="horizontal"`, `<titlebar>`) — без явного `height` по высоте; растяжение отключается явным размером по этой оси. Где растяжение не применяется (например, ширина контейнера в горизонтальном потоке), `Auto`-база равна `0`, и проценты по этой оси дают `0`. Корень и `<window>` занимают всё окно.
- Текст внутри заблокированной (`:disabled`) кнопки рисуется приглушённым цветом.
- Split `light` into `light-fw-core`, `light-fw-element-form`, `light-fw-behavior-validation`.
  Existing code using `light` continues to work with default features.
- Gated elements (`<select>`, `<checkbox>`, `<radio>`) now produce a clear
  compile-time error when used without the corresponding feature.

### Notes

- Поддержку доступности можно выключить переменной окружения `LIGHT_A11Y=0` или программно — `light::a11y::set_enabled(false)`.

