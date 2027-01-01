# Известные проблемы с тестами

## 0.25.0 (2027-01-01): pre-existing ephemeral-port race в dev::instance тестах

- **Симптом:** CI `Tests (windows-latest)` красный (run `53142032234`):
  `dev::instance::tests::detach_child_keeps_sidecar_on_failure` —
  `InstanceError::ForeignPort { port: 65341, pid: None }` при
  `DevInstance::acquire`; локально `cargo test -p light-fw-cli-core`
  проходит 606/606 (гонка не воспроизводится детерминированно).
- **Причина:** `TcpListener::bind("127.0.0.1:0")` → `drop(listener)` →
  `DevInstance::acquire` — между `drop` и проверкой порта другой процесс
  или параллельный тест может занять порт. Соседний тест
  `detach_child_removes_sidecar_on_ready` уже имел 10-try retry на
  `ForeignPort`; три теста вызывали `acquire(...).expect("acquire")` без
  ретрая.
- **Фикс:** единый helper `acquire_ephemeral(dir)` в `#[cfg(test)]`
  `crates/light-cli-core/src/dev/instance.rs` — до 10 попыток со свежим
  портом, ретрай только на `ForeignPort`; заменены все 4 места, ассерты
  сохранены, production-семантика не тронута. Коммит `ed97e0d`
  (`test: fix pre-existing ephemeral port race in dev instance tests`).
- **Приоритет:** закрыто.

## 0.25.0 (2026-12-31): alpha 3-run / beta retest — исходы (docs-rc)

- **Alpha run-1/2/3** (`verify/0.25.0/tester-alpha/run-{1,2,3}/REPORT.md`):
  install.ps1 PASS (OpenSSH fallback — friction, закрыто PR #64), lock/
  search/add/DevTools exit/option-label — баги, закрыты PR #64/#65.
  Top-level text `h=0`, `TableHandle`/`ListHandle` не `#[proxy]` (PartialEq),
  plugin `provides` — задокументированы; file-dialog интерактивно не
  тестировался (нативный диалог блокирует UI).
- **Beta retest** (`verify/0.25.0/tester-beta/REPORT.md`): PASS —
  install.ps1 beta + OpenSSH fallback, lock/check/doctor (позиционный
  `[ПУТЬ]`, не `--path`), GUI smoke. `lock/build/doctor --path` не
  существует (positional only) — уточнено в доки.
- **Pre-existing:** `cargo test -p light --no-default-features` — feature-gated
  CLI failures (см. ниже); `CARGO_TARGET_DIR` — локальная caveat (target
  26 GB перемещён на `Z:\light-target-backup` в run-3, не framework-баг).
- **Осталось:** wishlist — `light init --yes` (не существует), pack local
  plugin recipe (задокументирован), file-dialog интерактивный тест.

## 0.25.0 (2026-12-26): pre-existing cwd race в light-vdom image-тестах

- **Симптом:** CI `Tests (ubuntu-latest)` красный (run `51932448190`, job
  `160564314612`): `runtime_image_decodes_and_lays_out` —
  `<image> не удалось прочитать файл "temp.png": No such file or directory
  (os error 2)`; `test result: FAILED. 120 passed; 1 failed`.
- **Причина:** `runtime_image_decodes_and_lays_out` и
  `runtime_image_missing_file_returns_none` (`crates/light-vdom/src/runtime/tests.rs`)
  мутировали глобальный `std::env::set_current_dir(...)` и выполнялись параллельно
  в одном процессе — `std::fs::read("temp.png")` выполнялся в чужом каталоге.
- **Фикс:** абсолютный путь в `<image src>` вместо относительного, убрано
  `std::env::set_current_dir` из обоих тестов. Коммит `test: fix pre-existing
  cwd race in light-vdom image tests`.
- **Приоритет:** закрыто.

## S1.7 (0.25.0): BUG-01 / BUG-09 — регрессионные тесты

- **BUG-01**: `light-fw/tests/vmodel_no_form_features.rs`. Запуск:
  `cargo test -p light-fw --no-default-features --features elements-basic`.
  Доказательство падения без фикса — `verify/0.25.0/s1.7/2.1_negative_pre_fix.log`
  (и независимая проверка `verify/0.25.0/tester-s1.7/nofix_bug01_test.log`).
- **BUG-09**:
  - `light-cli-core/tests/templates_build.rs` (6 вариантов `light init`, offline).
  - `light/tests/cli.rs`: `dev_list_e2e_offline_builds_and_ready` +
    `dev_noninteractive_without_yes_list_available_exits_one_with_hint`.
  - Фикстура: `crates/light/tests/fixtures/list-e2e/`.
  - Доказательство падения без фикса — `verify/0.25.0/tester-s1.7/nofix_bug09_registry_test.log`,
    `verify/0.25.0/tester-s1.7/nofix_bug09_search_test.log` (скрипт запуска —
    `verify/0.25.0/s1.7/run_nofix_proof.ps1`; registry без `list` → тесты FAILED).

## 0.25.0 (2026-12-30): S1.7/S4.1/S4.2 — исходы

- **S1.7:** BUG-01/BUG-09 закрыты регрессионными тестами (см. раздел выше).
- **S4.1/S4.2:** e2e DevTools (30/30, включая `select` через
  `light devtools select`) и фикс фокуса (`focus` + persistent active token);
  пререлизные стадии alpha/beta/rc — по плану версии, реальные tag-прогоны
  `release.yml` отложены до alpha.
- **`detach_child` flake:** фикс `b2f2636` (Windows: дочерний процесс не
  наследует пайпы stdout/stderr) — закрыто.
- **Pre-existing (не фиксировано):** `cargo test -p light --no-default-features
  --release` — 33 failed (см. `docs/TODO_TESTS.md` ниже / отчёты S4.1);
  PS 5.1 manifest-warning (`unused workspace dependency light`); scratch-каталоги
  `crates/light-cli-core` init-тестов могут утекать. Все три — pre-existing,
  не регрессии 0.25.0; чинятся отдельными задачами.

## 0.24.0 (2026-12-22): кросс-матрица и macOS capacity

- **Cross-clippy unix-кода закреплён в CI (S5).** Job `cross-check` включает
  строку `windows-latest → x86_64-unknown-linux-gnu` для
  `cargo clippy -p light-fw-cli-core -p light-gui --all-targets --target
  x86_64-unknown-linux-gnu -- -D warnings`; локально на Windows его по-прежнему
  нужно прогонять перед push для правок `#[cfg(unix)]`-кода.
- **macOS capacity constraints.** GitHub периодически отменяет job’ы
  `macos-latest` до старта («The job was not acquired by Runner of type hosted
  even after multiple attempts», notice про capacity constraints). Это
  инфраструктура, а не код: смотрите аннотации job’а и перезапускайте
  `gh run rerun <id> --failed`; `cross-check` идёт с `max-parallel: 1`, чтобы
  не занимать несколько macOS-раннеров одновременно.
- **`bump-version` и semver 0.x.** Перед релизом проверяйте функциональные
  `^0.24`/`0.24.0` ссылки (metadata `core`, фабрики, `registry.toml`, шаблоны
  документации, фикстуры); ручные/генерируемые фабрики в `light-fw-ui` и
  `light-fw-icons` обновляются вместе с версией ядра.

## 0.23.0 (2026-12-17): уроки релиза — bump-version, фикстуры версий, EOL

- **`scripts/bump-version.{ps1,sh}`: список `known` обновлён до 18 крейтов**
  (добавлены `light-fw-css`, `light-fw-ui`, `light-fw-icons`; фикс `cc6fd00`).
  До фикса sanity-check проверял только 15 пакетов в `Cargo.lock` и молча
  пропустил бы рассинхрон версий новых крейтов.
- **Перед релизом проверять все `^0.22`/`0.22.0` в функциональных местах:**
  semver 0.x означает, что `^0.22` несовместим с `0.23.0`. Обновляются
  `core` в `[package.metadata.light]` (`light-element-form`,
  `light-behavior-validation`, `light-fw-ui`, `light-fw-icons`),
  `core_version_req` во всех фабриках `light-fw-ui`/`light-fw-icons`,
  дефолт в `light-macros/src/component.rs`, `registry.toml`, фикстуры
  `doctor/tests.rs`, `light/tests/fixtures/core-workspace`, `runtime/tests.rs`.
- **`bump-version.ps1` пишет CRLF:** `WriteAllLines` использует
  `Environment.NewLine`, поэтому после прогона на Windows нужно нормализовать
  затронутые `Cargo.toml` в LF (`git ls-files --eol`, `.gitattributes`).
- **E2E-набор 0.23.0:** обязательны `scripts/e2e-widgets.ps1` (73/73),
  `scripts/e2e-data-table.ps1` (44/44) и `scripts/e2e-devtools-metrics.ps1`
  (33/33); артефакты — в `verify/release-0.23.0/`.

## 0.22.0 (2026-12-12): уроки релиза — toolchain, unix-код, E2E cold start

- **Toolchain зафиксирован.** До 0.22.0 CI использовал движущийся
  `dtolnay/rust-toolchain@stable`: 11.12.2026 stable переехал 1.99.1 → 1.100.1,
  и новый clippy покраснил новый код (`needless_range_loop` в
  `light-gui/src/window/font.rs`), а `#[cfg(unix)]`-ветка `light-cli-core`
  вообще не компилировалась на Windows (`E0716`, `unused variable: tree`).
  Фиксы: `a0d3190`, `6adbddd`. Теперь версия закреплена в `rust-toolchain.toml`
  и в CI (`dtolnay/rust-toolchain@1.100.1`); обновлять осознанно, одним
  коммитом.
- **Обязательный cross-clippy unix-кода на Windows-машине.** Локальный clippy
  не компилирует `#[cfg(unix)]`. Перед push для крейтов с unix-ветками:
  `cargo clippy -p light-fw-cli-core -p light-gui --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`
  (нужен `rustup target add x86_64-unknown-linux-gnu`). Runtime-тесты
  Linux/macOS по-прежнему прогоняются только в CI.
- **E2E cold start.** Смена minor-версии инвалидирует `target/hot-build`;
  полная сборка `widgets-gallery` может занять больше 60 с и дать ложный
  «app not ready». Дефолт `-TimeoutSec` поднят до 300 с
  (`scripts/e2e-widgets.ps1`). Если и этого мало — prewarm:
  `cargo build -p example-widgets-gallery --features light-fw/dev-mode --target-dir target/hot-build`.

## macOS: `measure_excludes_line_gap` — латентный дефект, раскрыт в 880a48d (2026-11-27, FIXED)

**Симптом:** CI run 46032897413 на macos-latest красный на одном тесте
(`window::font::tests::measure_excludes_line_gap`, `font.rs:357`):
`assertion failed: (scaled.height() - height - scaled.line_gap()).abs() < 0.01`.
Всё остальное зелёное (light-gui lib 269 passed; 7 paint-тестов + canary — green).

**Статус: FIXED (5cf9e12).** Тест переписан под реальный контракт `measure()`
(не ослаблен), см. ниже. CI 46047811493 — 15/15 success (macOS зелёный).

**Причина (диагностика, чтение исходников ab_glyph 0.2.32 + ttf-parser):**
старый assertion строка 357 `(scaled.height() - height - scaled.line_gap())`
вырождается в `|line_gap| < 0.01`, потому что `ab_glyph::Font::height()` по
определению равен `ascent - descent` (и никогда не включает `line_gap`)
(`ab_glyph-0.2.32/src/scale.rs:118–127`, `src/font.rs:90–95`), а `height`
(второе значение `measure()`) = `ascent - descent` (`font.rs:320`). На Windows
(SEgoe UI) `line_gap == 0` → проверка тривиально проходила; на macOS загруженный
шрифт имеет ненулевой `line_gap` → проверка падала. Это проверка конкретного
загруженного шрифта, а не контракта `measure()`.

**Починено (тест переписан под реальный контракт, не ослаблен):**
`test(gui): assert real measure() contract instead of font-specific algebra`
(commit `5cf9e12`). Новый тест независимо (не через `measure()`) вычисляет
ожидаемую высоту как `scaled.ascent() - scaled.descent()` и ожидаемую ширину
как сумму `h_advance` по символам основного шрифта, и сравнивает их с фактическим
результатом `measure()`. Без tautology, без числового identity на `line_gap`.
Локально (Windows): 81 passed / 0 failed, включая все 7 paint-тестов + canary.
Окончательное подтверждение на macOS придёт со следующим CI-run'ом.

## PHASE4-02 (0.22.0): известное ограничение метрик текста

- **OPEN — свободная `font::measure` не знает про extra-шрифты (`font.rs:387`).**
  `paint/render.rs:133,135` (ширина переносов строк) и `:276,303` (подписи
  кнопок) используют свободную `font::measure(font, text, size)` — метрики
  **только основного** шрифта. Для строк с глифами extra-шрифтов (иконки)
  ширина расходится с `FontMetrics::measure` на доли пикселя. Визуально не
  проявляется: `<icon>` — самостоятельный узел, его глиф не попадает в
  переносимый текст. Если понадобится — считать ширину через `FontMetrics`
  или передавать метрики в paint.

## Открытые items из FIX6/FIX6b (2026-11-27)
- **OPEN — молчаливый skip в `font.rs:349` (закрыто коммитом `932beb2`/`5cf9e12`).**
  Все 4 font-dependent теста, которые молчаливо возвращались при недоступности
  системного шрифта, теперь печатают явную строку `SKIP: …` (с названием ОС)
  перед `return`. Места: `font.rs` `measure_excludes_line_gap` (в рамках
  `5cf9e12`), `font.rs` `whitespace_uses_primary_font` (в рамках `5cf9e12`),
  `menu.rs` `text_fits_vertical_line_box` + `ellipsized_text_fits_width`
  (в рамках `932beb2`). Тихие скипы запрещены инвариантом FIX6b.

- **Наблюдение (НЕ установленный баг) — Windows-лоадер подтягивает emoji/symbol-шрифты.**
  При диагностике измерений локально (Windows, Segoe UI) выяснилось, что
  `FontMetrics::load()` на Windows дополнительно подтягивает эмодзи/символьные
  fallback-шрифты (2 fallback'а в `fonts[]`). Это ожидаемое поведение
  (CANDIDATES + EMOJI_CANDIDATES), не баг — зафиксировано как наблюдение для
  осведомлённости, приоритет низкий.

- **OPEN — ticket «bundle font», `app.rs:81` (`Error::Font`).**
  Решение об бандлинге шрифта в крейт (вместо зависимости от системного)
  требует архитектурного решения: оставить ошибку `Error::Font` как есть,
  либо добавить bundled-шрифт как fallback. Пока architect не примет решение —
  item открыт, production-код не меняется (scope-gate FIX6).

## macOS font-discovery fix: `880a48d` (2026-11-27, закрывает root-cause CI-red)

`crates/light-gui/src/window/font.rs` — `FontMetrics::load()` теперь включает
macOS-пути (`/System/Library/Fonts`, `/System/Library/Fonts/Supplemental`) и
соответствующие кандидаты в списки поиска, поэтому на macos-latest системный
шрифт успешно закладывается. Это сняло root-cause красноты CI 46032897413.
Отдельно от этого фикса тест `measure_excludes_line_gap` имел собственную
латентную проблему (см. раздел выше) — она исправлена в `5cf9e12`.

## `light devtools move` / `move-leave` с runtime-templates — ИСПРАВЛЕНО в 0.21.0 (2026-11-24, фикс `f34b4a2`)

**Было:** при фиче `runtime-templates` команды `light devtools move --key <k>` /
`move-leave` возвращали `{ok:false}` для узлов с `@mouseenter`/`@mouseleave`:
DevTools диспетчировал событие только по статическому дереву
(`dispatch` / `dispatch_vmodel` / `dispatch_custom_event`), а runtime-обработчики
живут в таблице `handlers` сгенерированного макроса.

**Фикс (`f34b4a2`, `crates/light-gui/src/window/devtools.rs`):** в ветках
`MoveEnter` (~стр. 450) и `MoveLeave` (~стр. 477) после трёх статических
диспетчеров добавлен fallback
`window.component.invoke_handler(&key, event.clone())`.

**Проверка:** ручной E2E (`light devtools move --key <имя_обработчика>` →
`ok:true`, тултип появляется). Unit-теста нет — кандидат на регрессионный тест
в `crates/light-gui` (приоритет низкий).

**Важно для агентов:** в runtime-режиме ключ узла — **имя обработчика**
(`show_tip`), а не позиционный `.0.1`; реальный ключ брать из
`light devtools find` / `tree`. Документация синхронизирована (`docs/guide.md`).

## `light devtools find` по runtime-дереву — ИСПРАВЛЕНО в 0.21.0 (2026-11-24, фикс `f34b4a2`)

**Было:** `find --text "…"` не находил элементы, созданные динамически
(`v-if`/`<template>`) при фиче `runtime-templates`: поиск шёл по статическому
(compile-time) дереву `window.tree`.

**Фикс (`f34b4a2`, `crates/light-gui/src/window/devtools.rs:391`):** поиск идёт
по свежему результату `Component::render()` — runtime-дереву с актуальными
позициями. Документация синхронизирована (`docs/guide.md`).

## Pre-existing CI failures, починены в release/0.21.0 (2026-11-24)

- **Clippy `io_other_error`** — `crates/light-gui/src/devtools/server.rs:89`:
  `std::io::Error::new(ErrorKind::Other, …)` → `std::io::Error::other(…)`.
  Clippy `-D warnings` (rust 1.100.0) падает на всех 3 OS. Фикс: `16b7dd0`.
- **Image-test sandbox** — `crates/light-vdom/src/runtime/tests.rs:489`:
  `create_dir_all` / `fs::write` → os error 5 (PermissionDenied) на macOS CI
  и локально под DSH sandbox. Фикс: skip-guard — при недоступности ФС тест
  логирует `note: skipping` и завершается без panic (`16b7dd0`, `fb1f825`).
- **Clippy `derivable_impls`** — `crates/light-fw-ui/src/widgets/toast/mod.rs:72`:
  ручной `impl Default for ToastManager` → `#[derive(Default)]`. Стало жёсткой
  ошибкой только после того, как все upstream-крейты закомпилились чисто.
  Фикс: `4beaf87`.

## Pre-existing CI failures в light-cli-core: версия 0.21.0-alpha.1 vs захардкоженное 0.20 (2026-11-26)

**✅ ЗАКРЫТО (2026-12-21, T17/S3, commits `9f1018a` + `68b737a`, PR #17).**
Тесты закрыты: фикстуры выведены из `CARGO_PKG_VERSION`
(`compatible_core_req()`), единое правило pre-release синхронизировано с
`light-vdom` (`semver::VersionReq` + срезание pre/build у текущей версии).
Все 3 теста (`apply_creates_project_and_lockfile`,
`validate_ok_for_compatible_component`,
`validate_empty_provides_is_warning_not_fatal`) проходят
(gate-07/gate-08, см. отчёт T17 S3).

**Симптом:** 3 теста в `crates/light-cli-core` падают на всех 3 OS (Ubuntu, macOS, Windows):

- `init::tests::tests::apply_creates_project_and_lockfile`
  (`src/init/tests.rs:361`) — `assert_eq!(lock.core, expected_core)` где
  `expected_core = format!("{}.0", minor_version())`, а фактический `lock.core`
  содержит pre-release метку ядра (`0.21.0-alpha.1`).

- `metadata::tests::tests::validate_ok_for_compatible_component`
  (`src/metadata/tests.rs:188`) — манифест с `core = "^0.20"` ожидает `Ok`, но
  `LIGHT_CORE_VERSION = "0.21.0-alpha.1"` → semver `^0.20` не удовлетворяет
  `0.21.0-alpha.1` (по формальному semver pre-release ниже release).

- `metadata::tests::tests::validate_empty_provides_is_warning_not_fatal`
  (`src/metadata/tests.rs:246`) — аналогично: `core = "^0.20"` → IncompatibleCore
  вместо ожидаемого Warning(EmptyProvides).

**Причина:** те же 3 теста были красными **до** фикса `a090a2e`
(runs 45796590578 от 09:56, 45780448198 от 08:06). Fails в крейте, который **не
затрагивался** FIX1 (7 файлов: CHANGELOG.md, light-fw-ui×5, light-vdom — ни одного
ref'а на light-cli-core). Корневая причина: bump версий до `0.21.0-alpha.1`
(commit `897e032`) не обновил захардкоженные `"0.20"`/`"0.20.0"` в тестах
cli-core и логику `validate_metadata`, которая использует строгий `semver::VersionReq`
(там pre-release имеет семантику «ниже release», в отличие от старого
loose-matcher'а в `light-vdom`, который игнорировал pre-release).

**Фактическое исправление (закрыто):**
1. `light-cli-core` и `light-vdom` используют `semver::VersionReq` с единым
   правилом pre-release: у текущей версии ядра срезаются `pre`/`build`,
   требование применяется как есть.
2. Тестовые фикстуры и ожидания синхронизированы с текущей версией
   (`compatible_core_req()`, `LIGHT_CORE_VERSION`), без хардкода эпохи.
3. Версии cli-core и ядра синхронизированы в workspace.

**Приоритет:** закрыто (2026-12-21, T17/S3, commits `9f1018a` + `68b737a`, PR #17).

## crates.io S3: 404 на .crate-архивы (2026-11-14) — ✅ ЗАКРЫТО (2026-12-24, S1.3)

**Исправлено (`256edba`, S1.3):** загрузчик использует путь
`{download_url}/crates/<name>/<name>-<version>.crate` вместо старого
`…/<name>/<version>/download`; перед извлечением `Cargo.toml` проверяется sha256
по `version.checksum` из `GET {url}/api/v1/crates/<name>/<version>`.

**Было:** `https://static.crates.io/light-fw-html/0.18.0/download` возвращал
404 (NoSuchKey) для всех крейтов аккаунта gifoff. Проверено:
light-fw-html/0.18.0, light-fw-macros/0.18.0, light-fw-core/0.17.7 — все 404.

**Проверка после фикса:** e2e `light search light-fw-element-form --yes` → exit 0
(`.crate` скачан с crates.io, sha256 проверен, метаданные валидны); mock-тесты
покрывают 404/checksum mismatch.

## LIGHT_CORE_VERSION — версия cli-core, а не light (2026-11-14)

metadata::LIGHT_CORE_VERSION = env!("CARGO_PKG_VERSION") даёт версию
light-fw-cli-core, а не light (bin) или light-fw-core. Пока версии
синхронизированы — работает. При рассинхроне проверка `core = "^0.19"`
может дать ложный результат.

Приоритет: средний. Взять в 0.19.x (передавать версию из light bin).

## MSVC D8050: debug-сборка `light` с фичей network падает (2026-11-14)

light зависит от light-fw-cli-core с features = ["network"] → reqwest →
ring. На Windows MSVC debug сборка падает с D8050 (cmd line > 8 KB).
Release работает.

Workaround: `cargo build --release -p light`. Или clippy без network:
`cargo clippy -p light-fw-cli-core --no-default-features -- -D warnings`.
Пре-существующая проблема ring, не наша.

Приоритет: низкий (workaround есть).

## let mut warnings в dev.rs на non-Windows (2026-11-14)

Ложно-положительные clippy-warnings (`unused_mut`) в `crates/light-cli-core/src/dev.rs`
на non-Windows: переменные объявлены `let mut p`, но мутация происходит
только внутри `#[cfg(windows)]` блока — на Linux/MacOS `mut` реально
не используется.

**Не связано с D8050** — отдельная проблема.

Обойдено в 45082d0 через `#[cfg_attr(not(windows), allow(unused_mut))]`
в 4 местах (`fresh_bin_path`, `run_exe_path` + 2 теста). Логика не
менялась, только подавление предупреждения на non-Windows.

Приоритет: закрыто (workaround применён). Очистить, когда `let mut`
перестанет быть necessary (вынести `p` в scope, где мутация видна
везде).

## Локальные environmental failures (Windows EDR) (2026-11-14)

Локальные падения, которые **не воспроизводятся** на CI (Linux). Все
подтверждены на clean HEAD через `git stash` → не связаны с кодом
ветки.

### `example-dashboard` — avatar tests (2 шт.)

- `tests::avatar_too_large_is_rejected`
- `tests::avatar_oversized_dimensions_are_rejected`

Паника `fs::write(&path, ...).expect("temp file")` →
`Os { code: 5, kind: PermissionDenied }`. EDR/ACL блокирует запись
временного файла в `C:\Temp`. Файлы `examples/dashboard/src/main.rs`
не менялись в этой ветке.

### `light-fw-cli-core` — network-dependent integration (4 шт.)

- `tests/search_integration.rs` — 4 теста (mock server 404 / network)

Нужен локальный mock-сервер или доступ к сети, который в CI есть, а
локально (по EDR/сетевую политику) — нет.

**Как отлаживать локально:** использовать WSL или запускать эти тесты
на CI. Не трогать код `example-dashboard` и интеграционные тесты
пока не появится стабильная среда.

Приоритет: низкий (CI зелёный, локально обходится через WSL).

## Doctor test: exit code 1 — ЗАКРЫТО в 0.22.0 (2026-12-02, фикс `0db6959`)

**Было (2026-11-14):** `doctor_reports_core_version_from_workspace`
(`crates/light/tests/cli.rs`) ожидал **exit 1**, потому что фикстура
`core-workspace` была несовместима с bundled-реестром:
`[workspace.package] version = "0.18.0"` + `form/Cargo.toml: core = "^0.17"`,
а `registry.toml` уже требовал `^0.21` (caret для 0.x не пересекается).

**Фикс (`0db6959`, release/0.22.0):** фикстура синхронизирована с ядром 0.21
(`version = "0.21.0"`, `form core = "^0.21"`), тест вернулся к `.success()`
и проверяет реальный контракт: версия ядра из workspace + `✓`/«совместим»
у `light-fw-element-form`.

**Проверено:** `cargo test -p light --test cli -- doctor_reports_core_version_from_workspace`
→ `1 passed` (exit 0).

---

## Починено в 45082d0 (Stage 0, feature/plugin-api)

3 pre-existing failures в `crates/light/tests/cli.rs` устранены:

- `update_dry_run_reports_change` — версия из `ComponentRegistry::builtin()`
  вместо хардкода `0.7.0`.
- `update_applies_new_version` — ibid.
- `doctor_reports_core_version_from_workspace` — переписан под
  намеренную несовместимость фикстуры (см. раздел выше).

Фикстуры `core-workspace` синхронизированы: workspace `0.7.0` → `0.18.0`,
form `^0.7` → `^0.17`. `registry.toml` не тронут (production data,
бум в 0.19.0).

## Починено в 4a06ccf (release/0.21.0, CI-фикс)

### `runtime_image_missing_file_returns_none` (light-vdom, Linux CI)

Паника `test png written: Os { code: 2, kind: NotFound }` при `fs::write`.
Функция `write_test_png` брала базовый каталог из `CARGO_TARGET_DIR` —
который в GitHub Actions не задан как environment variable (cargo лишь
*использует* его во внутреннем пути), тесты получали относительный
путь `target/temp/...`, а cwd ≠ workspace root. В Windows-раунде
раньше работало потому, что `CARGO_TARGET_DIR` иногда попадал в env через
toolchain/кэширование, а на Linux/macOS — нет.

Фикс: `write_test_png` теперь строит путь от `CARGO_MANIFEST_DIR/../../..`
(abspath workspace root) + `target/temp/vdom-image-{sub}` — не зависит от
cwd и от presence `CARGO_TARGET_DIR`. Тесты не менялись — они корректно
ожидали работу с PNG-файксом, проблема была в пути.

Приоритет: закрыто. Коммит: 4a06ccf.

## Починено в da16407 (Stage 0, feature/plugin-api)

- `stop_without_active_session_fails` (crates/light-cli-core/tests/session.rs) —
  `stop_session` возвращала `Ok(path)` для несуществующей сессии, создавая
  пустые артефакты. Добавлен guard: `if !sessions_dir(cwd).join(id).is_dir()`
  → `Err(SessionError::NoActiveSession)`. Тест не менялся — он был написан
  под правильный контракт, код потерял проверку.