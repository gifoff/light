# AGENTS.md — правила для AI-агентов

Контракт для AI-ассистентов (OpenCode, Cursor, Copilot и др.), работающих в
репозитории **Light** (Rust, Windows/MSVC + Linux/macOS в CI). Цель: предсказуемое
качество, минимум регрессий, честные доказательства. Если правило мешает — не
игнорируйте его молча: задайте вопрос.

## 🚨 TL;DR

1. **Коммит компилируется.** Правка нескольких слоёв (vdom, layout, paint,
   runtime) — **один** коммит, а не серия «промежуточных».
2. **Доказательства, а не слова.** Меняли `layout`, `paint`, `init`, `dev` —
   приложите скриншот или лог smoke-теста. «Всё зелёное» без артефакта
   (команда + exit code + лог/PNG) не принимается.
3. **Документация — только с апрувом.** `docs/`, `README.md`, `CHANGELOG.md`
   меняются после явного «Применяй» (см. *Documentation-First*).
4. **Стоп-и-спроси** при конфликте с существующим кодом: не переписывать, не
   дублировать, спросить.
5. **Фикс = тест, падающий без фикса.** Артефакт падения и зелёный прогон — в
   отчёт. «Тест добавлен» без regression-proof не принимается.
6. **Минимальный дифф.** Никаких «заодно»: `pub` ради теста, форматирования
   соседних строк, чужих правок.
7. **Доказательства не коммитятся.** `verify/`, `target/temp/` — вне индекса;
   `git clean -xfd` запрещён (уничтожает доказательства).
8. **Релиз:** пустой `git status --short` → bump отдельным коммитом
   `chore(release): bump to X.Y.Z` → тег → публикация.
9. **Совместимость по умолчанию.** Новое поведение — аддитивно (фича, атрибут,
   вариант), а не смена смысла существующего. Разрыв публичного контракта —
   только после «Применяй» и с миграцией (см. § 3).

## Четыре обязательных правила

### 1. Documentation-First (Propose & Approve)

Документация в проекте первична, но менять её может только пользователь.

1. **Читать до правок.** Перед архитектурными изменениями, новыми элементами,
   фичами и правками CLI изучите `docs/ARCHITECTURE.md`, `docs/COMPONENT_MODEL.md`,
   `docs/guide.md`, `docs/cli.md` — чтобы не нарушить заложенные принципы.
2. **Propose & Approve.** Если код требует правок документации, выведите блок
   **«📝 Предлагаемые изменения в документации»**: точные файлы, разделы, текст
   (или diff). Дождитесь явного «Применяй». Только потом редактируйте `.md`.
3. **Синхронизация.** После апрува обновите все релевантные файлы
   (`README.md`, `docs/quickstart.md`, `docs/guide.md`, `docs/RELEASING.md`, …)
   и оглавление (TOC), если добавлены разделы.
4. **Никаких «фантомных» фич.** Нельзя описывать то, чего нет в коде, и нельзя
   оставлять упоминания удалённых функций.
5. **Проверяйте факты в коде.** Формулировка «должно работать так» из ТЗ/памяти —
   не основание для записи в доку. Сначала `grep`, тест или запуск.

### 2. Стоп-и-спроси при конфликте с существующим кодом

Если файл/функция/структура **уже существует** и имеет семантику, отличную от
ТЗ (или ТЗ её не описывает) — остановитесь и спросите. НЕ переписывать, НЕ
удалять, НЕ создавать параллельную версию (`*_v2.rs`, `new_*.rs`).

**Триггеры:**

1. Файл уже есть, а ТЗ предполагает его «создать» → прочитайте его.
2. Сигнатура/поведение функции не совпадает с ТЗ → `grep` по вызовам.
3. Структура данных уже определена с другими полями → `grep` использования.
4. Тесты уже покрывают поведение, которое ТЗ хочет изменить → тесты = контракт.
5. Несколько кандидатов на «место» (два модуля с похожей ролью) → не угадывать.
6. ТЗ противоречит себе, `AGENTS.md` или `docs/ARCHITECTURE.md` /
   `docs/COMPONENT_MODEL.md`.
7. Изменение меняет публичный контракт (см. § 3) — особенно если существующий
   тест это фиксирует.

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

Почему это критично: скрытая регрессия всплывает только на e2e; удалённые тесты
откатывают ранее принятые решения; параллельный модуль через 3 месяца никто не
отличит от основного. Один вопрос — минута, переписывание с откатом — часы.

**Связанные правила:** Documentation-First (для `.md`), «правило доказательств»
(для UI/CLI). Логика у всех одна: **не угадывай — уточняй**.

### 3. Обратная совместимость: разрыв контракта — только по решению пользователя

Публичный контракт Light — это не только Rust API. Разрывом считается любое
изменение, из-за которого проект пользователя перестаёт собираться или вести
себя как раньше:

- Rust API: публичные типы, функции, трейты, варианты `enum`, поля структур;
- разметка: имена тегов, атрибутов, директив, семантика `{{ }}` и `v-*`;
- события: варианты `Event`, имена `@`-обработчиков, ключи узлов (включая
  приоритет выбора ключа в runtime);
- протокол DevTools (TCP-команды и JSON-поля), CLI-флаги и коды выхода,
  формат `light.config.json`, Cargo-фичи (удаление фичи = разрыв);
- plugin ABI: `CustomElement`, `EventCtx`, `core_version_req`, поля фабрики;
- сгенерированные `AGENTS.md` / `docs/guide.md` — то, что пользователь
  копирует в свой проект.

Правила:

1. **По умолчанию — аддитивно.** Новое поведение включается новой фичей, новым
   атрибутом или новым вариантом, а не сменой смысла существующего.
2. **Разрыв требует явного решения.** Обнаружив конфликт «как есть» против
   «как надо», остановитесь по правилу 2 «Стоп-и-спроси» и укажите: что
   ломается, кто пострадает, есть ли аддитивная альтернатива, цена миграции.
   Без «Применяй» разрыв не делается.
3. **Ломающее изменение сопровождается миграцией**: запись в `CHANGELOG.md`
   (`### Breaking`), раздел миграции в `docs/guide.md`, при возможности —
   deprecated-путь на один минор.
4. **Тесты — контракт.** Существующий тест, падающий из-за «улучшения», —
   сигнал о разрыве, а не помеха. Удалять/ослаблять его можно только вместе с
   решением о разрыве.
5. **Внутреннее — не контракт.** Приватные модули, `pub(crate)`,
   `doc(hidden)` и раскладка файлов меняются свободно; но если элемент попал
   в пример или документацию как публичный — он контракт.

## Окружение: Windows / MSVC

- **TEMP/TMP.** Антивирус/CFA блокирует temp-файлы дочерних процессов cargo
  (OS error 5), а линкер падает с LNK1104, если каталога нет. В каждом
  PowerShell-скрипте/сессии — первыми строками:

  ```powershell
  $env:TEMP = "C:\dev\rust_projects\light\target\tmp"
  $env:TMP  = $env:TEMP
  New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null
  $env:CARGO_BUILD_JOBS = "2"
  [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
  $OutputEncoding = [System.Text.Encoding]::UTF8
  ```

- **Кодировка.** PS 5.1 и pwsh 7.x декодируют native-вывод по-разному: без
  UTF-8 в консоли кириллица превращается в mojibake (`Ð`, `├`). Настройка
  консоли **не заменяет** фикс в коде (см. «Ловушки»).
- **D8050.** `cargo build -p light` (debug) с фичей `network` (`reqwest` → `ring`)
  превышает лимит командной строки MSVC. Обход: `--release`, либо
  `--no-default-features`, полный прогон — в CI (Linux).

## Сборка, линт, тесты

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo build --all-targets
cargo test --workspace --all-features -j 2 --no-fail-fast
```

- Локальный минимум перед push (если `ring` блокирует debug-сборку):

  ```powershell
  $env:CARGO_BUILD_JOBS = "1"
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --no-default-features -- -D warnings
  cargo test --workspace --all-features --release -j 2 --no-fail-fast
  ```

- **У пакета `light` нет lib-таргета.** `cargo test -p light --lib` падает
  (`no library targets found`). Юнит-тесты бинаря:
  `cargo test -p light --no-default-features -j 2 --no-fail-fast`.
- **Крейт изменён — прогон полный, не `tail`.** И lib, и все тесты; лог — в отчёт.
  «0 тестов» ≠ «проверено»; «static build» ≠ «static tests».
- **Правка макросов** (`crates/light-macros`) — перед финальным прогоном
  `cargo clean -p light-fw-macros` (см. «Ловушки», стухший прок-макрос).
- Очистка точечная: `cargo clean -p <crate>`. `cargo clean` целиком сносит
  `target/temp` с доказательствами.

## CI (.github/workflows/ci.yml)

15 джобов: `fmt` (Linux), `docs` (`mdbook build`), `clippy` (3 OS), `test` (3 OS,
+ `cargo bench --no-run`), `build-default` (Windows, примеры без
`--all-features`), `features` (Linux, 6 вариантов
`cargo test -p light-fw --no-default-features --features "…"`).

Обязательные правила:

1. **Локальный прогон перед push** (см. выше). 0 failed — можно пушить.
2. **D8050** — `--release` или `--no-default-features`, см. `docs/TODO_TESTS.md`.
3. **`CARGO_BUILD_JOBS` в workflow** — не пустая строка, а `'default'` или число.
4. **Features-джобы** — таргет `-p light-fw` (не `-p light`).
5. **После push** — смотреть CI PR; красный фиксить немедленно.

**Нельзя:** отключать джобы (`if: false`, `continue-on-error: true`), добавлять
`#[ignore]`, мержить с красным CI, пушить в master без PR (кроме согласованных
hotfix).

### Чтение логов CI

`GH_TOKEN` — read-only (`Actions: read`, `Contents: read`). Если CI красный,
**обязательно** посмотрите точный лог, прежде чем писать «вероятно,
pre-existing/окружение»:

```bash
gh run list --branch release/0.22.0 --limit 3
gh run view <run-id>
gh run view <run-id> --log-failed   # главная команда
```

Токеном **нельзя**: `git push`, `gh pr merge`, `gh api -X DELETE`. Push/PR
выполняет пользователь; изменения кода — только локально через `git`.

## Development Workflow

1. **Контекст.** `docs/ARCHITECTURE.md` + релевантные разделы `docs/guide.md`
   (для пользовательского проекта — сгенерированный `AGENTS.md`).
2. **План.** Декомпозиция на 3–5 шагов; шаг = коммит + проверка.
3. **Конфликты.** Пройдите триггеры «Стоп-и-спроси» до написания кода.
4. **Реализация.** Идиоматичный Rust, минимум аллокаций, стиль окружения.
5. **Гейты.** `fmt` → `clippy -D warnings` → `test` (точный набор фич).
6. **Smoke (UI/CLI).** Менялся `init`/`dev`/`layout`/`runtime` → чистый проект
   `light init test-smoke`, `light dev`, окно + текст + DevTools + скриншот.
7. **Документация.** Блок «📝 Предлагаемые изменения» → ждать апрув → внести.
8. **Коммит.** Conventional Commits: `feat:`, `fix:`, `refactor:`, `test:`,
   `docs:`, `chore(release):`. Один коммит = одна причина; сообщение описывает
   только то, что в диффе.

## Git: push, ветки, коммиты

**Push.** Если `git push` просит пароль — подставьте токен явно, иначе процесс
зависнет на невидимом окне Credential Manager:

```powershell
$token = $env:GH_TOKEN
if (-not $token) { $token = [System.Environment]::GetEnvironmentVariable("GH_TOKEN","User") }
$env:GIT_TERMINAL_PROMPT = "0"
git -c "credential.helper=" push "https://x:$token@github.com/gifoff/light.git" HEAD:<ветка>
```

`x` перед `:$token@` — любая непустая логин-строка (используется только Bearer).
Токен никогда не выводить в лог (маскировать `[regex]::Replace(...)`).

**Ветки.** Минорная версия — ветка `release/X.Y.0` от `master` с зелёным CI.
Мерж — только после всех этапов версии, CI 15/15, docs + CHANGELOG + bump.
Крупные подзадачи — `feat/X.Y.0-<тема>` от release-ветки (мерж в release, не в
master). CI `ci.yml` реагирует только на `master`, поэтому Draft PR
`release/X.Y.0 → master` создаётся в первый день (название
`Release X.Y.0: <краткое описание>`), push в release-ветку обновляет PR.

## Pre-existing failures: чинить, а не игнорировать

Красный CI блокирует мерж, даже если падение «не наше».

1. **Докажите, что pre-existing:** `git stash` → прогон на чистом HEAD →
   `git stash pop`. Падает на HEAD — pre-existing, проходит — наш баг.
2. **На релизной ветке — найдите виновника:** `git log -- <файл>`,
   `git show <hash>`; регрессия нашей ветки — не pre-existing.
3. **Чините в этой же ветке** отдельным коммитом `test: fix pre-existing <…>`
   или `ci: fix pre-existing <…>`.
4. **Задокументируйте** в `docs/TODO_TESTS.md`: что было сломано, причина,
   хеш фикса. Если починить нельзя — приоритет и явный TODO-комментарий
   (в т.ч. если временно отключается джоба).

Частые причины: хардкод версий (читать из `registry`/`env!`/фикстур), flaky
тайминг (`sleep(1-10ms)`/монотонный счётчик), платформенные пути
(`#[cfg(windows)]`), сеть в unit-тестах (mock, не реальная сеть), god-test
(разбить).

## Release Workflow

**Публикация при непустом `git status --short` запрещена.**

1. **Bump** во всех `Cargo.toml` + `Cargo.lock`; для новых крейтов
   `core = "^X.Y"`, `core_version_req` и `registry.toml` — в одном коммите.
2. **CHANGELOG.md** — раздел по Keep a Changelog, дата релиза, честный список.
3. **Коммит и тег:** `chore(release): bump to X.Y.Z` → `git tag -a vX.Y.Z`.
4. **Push и публикация** — на стороне пользователя (у агента read-only токен и
   нет `CARGO_REGISTRY_TOKEN`). Команда: `light publish --yes --skip-gates --no-verify`.
5. **Проверка:** `cargo search light --limit 1` и наличие всех крейтов.

В воркспейсе **17 публикуемых крейтов** (включая `light-fw-devtools-web` —
зависимость бинаря `light` и `light-fw-icons`). Актуальный порядок —
`docs/RELEASING.md`.

## Стиль кода

- **Формат:** `cargo fmt` (`.rustfmt.toml`), 4 пробела, строка ≤ 100 символов.
- **Именование:** типы `PascalCase`, функции/модули `snake_case`, константы
  `SCREAMING_SNAKE_CASE`.
- **Импорты:** `std` → внешние крейты → `crate`.
- **Ошибки:** в библиотеках — `thiserror`, `anyhow` запрещён; в бинарях
  `anyhow` допустим; без `unwrap()`/`expect()` в production-коде.
- **Данные:** `serde` + `derive`, типизированные структуры вместо
  `serde_json::Value`, строковые параметры — `impl Into<String>`.
- **Док-комментарии:** обязательны для публичных элементов; примеры должны
  компилироваться (`cargo test`).
- **Размер файла:** ~500 строк — предел; больше — разбить на подмодули
  (исключение: интеграционные тесты в `tests/`).
- **Временные файлы:** только `target/temp/` (в `.gitignore`) или вне репозитория
  (`C:\Temp\light-plugin-e2e\<stage>\`). Отчёты `REPORT-*.md`, дампы логов и
  скрипты в корне, `crates/`, `docs/`, `examples/` — запрещены.

## Ловушки, проверенные на практике (0.20–0.22)

1. **Стухший прок-макрос.** Cargo может переиспользовать старую экспансию
   `light-macros`: тест падает на исправленном коде или «зеленеет» на старом.
   Перед финальным прогоном — `cargo clean -p light-fw-macros`; при сомнении —
   `cargo expand` (на stable `RUSTC_BOOTSTRAP=1`) и grep сгенерированного
   `dispatch` (ожидается `let by_model` до `dispatch_by_name`).
2. **`--lib` у bin-крейта** не существует (см. «Сборка, линт, тесты»).
3. **EOL-дрейф невидим для `git status`.** `.gitattributes` требует `*.md` с LF;
   рабочая копия может быть CRLF, а git молчит. Гейты сравнивают **байты**.
   Проверяйте `git ls-files --eol <файл>` (`i/lf w/lf`) и `git diff --stat`
   (ожидается N строк, а не «весь файл»); синхронизируйте копированием файла.
4. **Mojibake — два слоя.** Клиент DevTools раньше читал ответ как Latin-1
   (`byte as char`) **и** консоль декодирует native-вывод в OEM. Нужны оба
   фикса: UTF-8 в коде и `[Console]::OutputEncoding` в скрипте. Проверка в
   smoke-логе: кириллица есть, `Ð`/`├`/U+FFFD нет.
5. **Static и runtime — два пути.** Любое поведение проверяйте в обоих режимах.
   Runtime-шаблон может целиком откатиться на static (маркеры
   `runtime-шаблон не разобрался`, `runtime parse failed`) — тогда «runtime-тест»
   проверяет не то. Эталон: `v-model` пишется **до** `@click` (как в DOM).
6. **`git status` не доказательство.** Скрывает EOL-дрейф, ignored-файлы и
   нормализацию; проверяйте содержимое, `git ls-files --eol`, `git diff --stat`.
7. **Красный гейт чинят, а не «документируют».** «Don't fix; document only» для
   обязательного гейта отклоняется; регрессия ветки — не pre-existing.
8. **Не расширять API ради теста.** Приватные элементы корня крейта видны
   дочерним модулям — `pub` для теста не нужен.
9. **Один прогон — не доказательство.** Ложный зелёный и ложный красный бывают
   одинаково. Спорный результат перепроверяйте после пересборки/`cargo expand`.
10. **Визуальный дефект** — только после pixel/layout-зонда; stale hot-run EXE
    даёт ложные кадры.
11. **Незнакомые изменения в дереве — не «артефакт».** Если `git status` /
    `git diff` показывает файлы, которых вы не трогали, — прочитайте дифф и
    остановитесь с вопросом. Списывать их на «stale stat-cache» или
    «нормализацию» запрещено: это чужая работа (архитектор, пользователь), и её
    нельзя перезаписывать. Правки в одном рабочем дереве двумя исполнителями
    одновременно недопустимы.

## UI-тестирование через DevTools

С 0.21.0 фоновый запуск встроен в CLI — PowerShell/`Start-Process` не нужны.

```bash
light dev --agent --detach --no-web      # JSON {ok,pid,devtools_port,web_port,log}
# {"ok":true,"pid":12345,"devtools_port":9229,"web_port":9228,...}
# подождать 3-5 с, пока откроется окно

light devtools find --tag button --text "+1"   # {key, tag, rect}
light devtools click    --key <key>
light devtools dblclick --key <key>
light devtools mouse-down  --key <key> [--button left|right|middle]
light devtools mouse-up    --key <key> [--button left|right|middle]
light devtools move        --key <key>   # @mouseenter
light devtools move-leave  --key <key>   # @mouseleave
light devtools mouse-move  --key <key>   # @mousemove
light devtools wheel       --key <key> [--dx N] [--dy N]  # @scroll; +dy = вниз
light devtools type  --key <key> "Hello"
light devtools key   --key <key> Enter   # регистр не важен
light devtools state                     # {window_token, vdom, state, layout}
light devtools tree
light devtools shot --path shots         # shots/<YYYYMMDD_HHMMSS>.png
light devtools session stop              # summary.md
light dev --stop                         # остановить supervisor + приложение
```

- **Ключи в runtime-режиме (0.22.0; `@scroll` — 0.23.0).** Если у элемента есть
  обработчик, ключ —
  **имя обработчика** по приоритету `@click` → `@dblclick` → `@mousedown` →
  `@mouseup` → `@mouseenter` → `@mouseleave` → `@mousemove` → `@keydown` →
  `@keyup` → `@scroll` (литеральный `key="…"` выигрывает). Позиционные `.0.1` для
  `click`/`move`/`type` в этом режиме **не работают** — берите ключ из `find`/`tree`.
- **Сложный обработчик** (`save('x')`, `Dom::…`) без `key="..."` откатывает
  шаблон на static-дерево: обработчик работает, hot-reload разметки — нет.
- **`click` — настоящий клик:** невалидная форма поглощает `@click` (как у
  пользователя). Для проверки обработчика сначала сделайте форму валидной.
- **`find --tag` не находит Custom-корни** (`<icon>`, `<progress>` и др.):
  у них `tag == ""`. Ищите по `--attr aria-label=…` или по глифу в `tree`.
- **`--detach` без редиректа вывода** (PS 5.1 с `>`/`Tee` вешает пайп).
  Статус экземпляра — `.light/dev-instance.json`; порты фиксированы:
  DevTools 9229, Web UI 9228 (без фолбэка).
- **`light dev` и CWD.** Бинарник резолвится по имени пакета: `[[bin]]` с другим
  именем ломает hot-reload («build succeeded but binary not at …»). Дочерний
  процесс наследует CWD запуска — `light.config.json`, `assets/` и runtime
  `<image src>` ищутся от каталога запуска, поэтому запускайте из каталога
  проекта/примера.
- **`<text>` — поле ввода**, требует `v-model`, не может содержать дочерних
  элементов. Для вывода текста — `<div>`/`<span>` с `{{ поле }}`.
- **Web UI** — `http://127.0.0.1:9228` (`--no-web`, `--web-port`), SSE каждые
  500 мс; без приложения — «Ожидание приложения…».

### Известные ограничения 0.22.0

`select` нельзя переключить через DevTools; `aria-label` на кастомных элементах
теряется; `<tooltip>`/`<dialog>`/`<progress>`/`<toast-container>` игнорируют
`pointer-events`; `<progress>` игнорирует `width`; невалидные `size`/`color` у
`<icon>` молча игнорируются. Это ограничения, а не образец для новых фич —
фиксируйте их в отчёте, не «чините молча» вне ТЗ.

## Headless-проект (без GUI)

```bash
light init my-headless --headless
cd my-headless
cargo run
```

Проект зависит только от `light-fw-core` с `default-features = false` (проверка:
`cargo tree | grep winit` → пусто), содержит пример `Property` + `watch`, без
`templates/` и `light.config.json`. DevTools недоступен — в отчёте это
примечание, а не «не смог проверить».

> ⚠️ **Не читайте исходники фреймворка ради синтаксиса.** В пользовательском
> проекте источник истины — сгенерированный `AGENTS.md` и `docs/guide.md` плюс
> вывод компилятора. `grep` по `crates/light-vdom`, `crates/light-macros`,
> `crates/light-cli-core` для выяснения синтаксиса шаблонов запрещён.

## Дефолтная иконка окна

Хранится как **сырые RGBA-байты** (без image-кодека, чтобы `light-fw-core` не
тянул зависимости):

- `crates/light-core/assets/default_icon.rgba`, 128×128, `[R,G,B,A]` построчно,
  ровно **65 536 байт** (layout `winit::window::Icon::from_rgba`);
- встраивается через `include_bytes!` в `crates/light-core/src/window/icon.rs`.

Конвертация (Python + Pillow):

```python
from PIL import Image
import os

SOURCE, DST, SIZE = "logo.png", "crates/light-core/assets/default_icon.rgba", 128
im = Image.open(SOURCE).convert("RGBA").resize((SIZE, SIZE), Image.LANCZOS)
data = im.tobytes("raw", "RGBA")
assert len(data) == SIZE * SIZE * 4
os.makedirs(os.path.dirname(DST), exist_ok=True)
open(DST, "wb").write(data)
```

После замены: `cargo build -p light-fw-core` и
`cargo test -p light-fw-core --lib window::icon` (тесты проверяют длину,
прозрачный угол (0,0), непрозрачный центр (64,64) и оба типа пикселей).

## Отчёт агента

В отчёте обязательно: что изменено (файлы), команды и exit code, число тестов и
точный набор фич, smoke/скриншоты с путями, что **не** удалось проверить, и
список найденных багов/ограничений с путями фикса. Ссылки на релевантные доки —
в каждом ТЗ. В конце главы/крупного блока — полный E2E всех виджетов и событий
(скриншоты «до/после», таблица проб, подтверждение отсутствия регрессий) как
гейт приёмки в чате.

## Запрещённые практики

- ❌ `unwrap()`/`expect()` в production-коде без крайней необходимости;
  `panic!()` для ожидаемых ошибок; `unsafe` без обоснования.
- ❌ Хардкод значений, которые могут быть параметрами; игнорирование
  предупреждений компилятора и Clippy.
- ❌ Публикация (`light publish`) при непустом `git status`.
- ❌ Правки `layout.rs`/`runtime.rs` без визуального подтверждения.
- ❌ Самостоятельное редактирование `.md` без апрува; описание несуществующего.
- ❌ Переписывание/удаление существующего кода при конфликте с ТЗ; параллельные
  версии (`*_v2.rs`, `new_*.rs`).
- ❌ Коммит доказательств (`verify/`, `target/temp/`) и `git clean -xfd`.

## Дополнительные ресурсы

- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- [Clippy Lints](https://rust-lang.github.io/rust-clippy/master/index.html)
- [Rust Performance Book](https://nnethercote.github.io/perf-book/)
- `docs/ARCHITECTURE.md`, `docs/COMPONENT_MODEL.md`, `docs/guide.md`,
  `docs/cli.md`, `docs/RELEASING.md`, `docs/TODO_TESTS.md`
