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