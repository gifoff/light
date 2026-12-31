# Публикация релиза

Короткая инструкция для мейнтейнеров Light. Публикация выполняется вручную:
токен crates.io не хранится в репозитории.

## 1. Подготовка

1. **Убедитесь, что рабочее дерево абсолютно чистое.** Выполните `git status --short`. Если есть модифицированные файлы, закоммитьте их. **Публикация с грязным деревом приведет к сбою.**
2. Проверьте, что версия обновлена во всех манифестах и внутренних зависимостях.
   Для крейтов-плагинов (`light-fw-ui`, `light-fw-icons`, компоненты) версия
   ядра задаётся **в трёх местах**, и все три нужно поднять одновременно:
   `[package.metadata.light] core` в `Cargo.toml`, `core_version_req` в
   фабрике (`src/lib.rs`) и `core`/`version` в `crates/light-cli-core/registry.toml`.
   Например, для 0.24.0: `core = "^0.24"`, `core_version_req: "^0.24"`,
   `version = "0.24.0"` в реестре.
3. Обновите `CHANGELOG.md` и `docs/ROADMAP.md`.
4. Прогоните проверки:

   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets --all-features -- -D warnings
   cargo test --workspace --all-features
   cargo build --workspace
   ```

   На Windows (MSVC) ограничьте параллелизм:
   ```powershell
   $env:CARGO_BUILD_JOBS = "1"
   cargo clippy --workspace --all-targets --all-features -- -D warnings
   cargo test --workspace --all-features -j 2
   ```

   Версия Rust зафиксирована в `rust-toolchain.toml` (CI ставит её же через
   `dtolnay/rust-toolchain@1.100.1`). Если в крейтах есть `#[cfg(unix)]`-код
   (сейчас — `light-fw-cli-core`), на Windows-машине дополнительно проверьте
   его компиляцию под Linux-таргет:

   ```powershell
   rustup target add x86_64-unknown-linux-gnu   # однократно
   cargo clippy -p light-fw-cli-core --all-targets --target x86_64-unknown-linux-gnu -- -D warnings
   ```

5. Прогоните E2E-раннер по виджет-галерее (обязателен для релиза):

   ```powershell
   pwsh -NoProfile -File scripts/e2e-widgets.ps1 -OutDir verify\release-X.Y.Z\e2e
   ```

   Ожидаемый результат: exit 0 и `PASS (N/N)` (все виджеты/события), PNG-скриншоты
   «до/после» в `verify/release-X.Y.Z/e2e/`. Негативные сценарии не обязательны
   для релиза, но фиксируются в отчёте.

## 2. Вход в crates.io

Создайте токен на <https://crates.io/settings/tokens> и выполните:

```bash
cargo login
```

Токен не должен попадать в терминальный вывод, скриншоты или отчёты. Для
неинтерактивного запуска берите его из файла и удаляйте из окружения после
публикации: `$env:CARGO_REGISTRY_TOKEN = (Get-Content <файл> -Raw).Trim()`,
затем `Remove-Item Env:CARGO_REGISTRY_TOKEN`. При утечке — немедленно отзовите
токен на crates.io и выпустите новый.

## 3. Проверка пакетов

Сначала выполните dry-run:

```bash
light publish --dry-run
```

Перед dry-run очистите локальные артефакты:
`cargo clean -p example-dashboard`.

## 4. Публикация

Рекомендуемый способ — `light publish`:

```bash
light publish
```

Для неинтерактивного запуска (CI):

```bash
light publish --yes --skip-gates --no-verify
```

Полезные флаги: `--allow-dirty`, `--skip-gates`, `--no-verify`,
`--only <крейт>`.

## 5. Тег и проверка

После успешной публикации всех 17 публикуемых крейтов создайте тег:

```bash
git tag -a vX.Y.Z -m "Release X.Y.Z"
git push origin master
git push origin vX.Y.Z
```

Проверьте результат:

```bash
cargo search light
cargo install light --version X.Y.Z
```

Отдельно проверьте, что опубликованный граф зависимостей резолвится из
crates.io (не через path-зависимости): создайте проект во временном каталоге и
соберите его.

```bash
light init smoke-release
cd smoke-release
cargo check
```

Ожидается: `light-fw vX.Y.Z` скачан с crates.io, `cargo check` — exit 0.

## 6. Релизный pipeline (GitHub Release, `release.yml`)

Тег `v*` запускает `release.yml`: job `check-version` сверяет версию тега с
`[workspace.package].version` (несовпадение — fail). Job `build` собирает
**8 таргетов**: `x86_64`/`aarch64` Linux (gnu и musl), `x86_64`/`aarch64`
Windows MSVC, `x86_64`/`aarch64` macOS — через pinned toolchain
`dtolnay/rust-toolchain@1.100.1`; Linux non-native — через
`houseabsolute/actions-rust-cross@v1`, Windows ARM64 — best-effort (поиск
`link.exe` в VS). Архивы: `.tar.gz` (Linux/macOS), `.zip` (Windows).

Job `aggregate` (ubuntu) собирает все артефакты, затем **fail-closed** проверяет
секреты: `LIGHT_RELEASE_SSH_KEY` (OpenSSH private key), `LIGHT_PACK_SIGNING_KEY`
и `LIGHT_PACK_PUBKEY` (оба — ровно 64 hex); отсутствие/невалидность — workflow
прерывается, ничего не публикуется. Порядок:

1. `pwsh scripts/package-components.ps1` — пакеты компонентов из
   `registry.toml` + детерминированный `components-<version>.json`
   (`schema: 1`, `version`, `commit`, `components[]`: `name`/`version`/
   `kind`/`light_compat`/`pack`/`signature`/`sha256`/`sig_sha256`/`size`/
   `features`/`tags`);
2. `pwsh scripts/make-release-manifest.ps1` — `light-release.json` (`schema: 1`),
   `SHA256SUMS` (архивы, `.lightpack`, `.sig`, индекс) и `SHA256SUMS.sig`
   (подпись `ssh-keygen -Y sign -n light-release`).

**Пререлизные стадии (alpha → beta → rc):** версия `X.Y.Z-alpha.N` /
`-beta.N` / `-rc.N`, коммит и тег, GitHub prerelease; crates.io-публикация
пререлиза — только по решению пользователя на каждой стадии. Установка
пререлиза: `install.ps1 -Version X.Y.Z-beta.N` (или `LIGHT_VERSION=… sh
install.sh`); проверка тега/версии — `check-version` в `release.yml`.
Release assets — архивы 8 таргетов, `.lightpack`, `.sig`,
`light-release.json`, `SHA256SUMS`/`SHA256SUMS.sig`,
`components-<version>.json`, без сырого `light`.

Публикация — `gh release create/upload` (только при push тега); шаги —
`pwsh` (не `powershell`). Пререлизные стадии: `alpha` → `beta` → `rc`
(`X.Y.Z-alpha.N` / `-beta.N` / `-rc.N`), независимое тестирование, затем финальный
тег. Ограничения: Windows ARM64 — best-effort; кодовая подпись (Authenticode)
не применяется; `light-widget-datepicker` — placeholder, не пакуется.

## Важно

- Опубликованную версию нельзя перезаписать. Если публикация оборвалась
  после части крейтов, исправьте проблему, сделайте bump до следующей версии
  и запустите `light publish` снова (он пропустит уже опубликованные крейты).
- Не публикуйте с грязным рабочим деревом.
- Тег ставьте только на проверенный коммит, из которого собраны пакеты.

Порядок публикации крейтов (по цепочке зависимостей; вычисляется
автоматически топологической сортировкой):

1. `light-fw-css`
2. `light-fw-html`
3. `light-fw-cli-core`
4. `light-fw-devtools-web`
5. `light`
6. `light-fw-macros`
7. `light-reactivity`
8. `light-vdom`
9. `light-gui`
10. `light-render-cpu`
11. `light-render-gpu`
12. `light-fw-core`
13. `light-fw-behavior-validation`
14. `light-fw-element-form`
15. `light-fw`
16. `light-fw-ui`
17. `light-fw-icons`

> `light-fw-devtools-web` — internal crate. Публикуется, потому что
> `light` (bin) зависит от него. Не позиционируется как компонент.