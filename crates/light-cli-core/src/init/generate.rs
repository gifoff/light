use std::path::PathBuf;

use super::config::{AGENTS_CORE_MD, AGENTS_DEVTOOLS_MD, CLI_MD, QUICKSTART_MD, minor_version};
use super::types::{InitComponent, InitOptions};
use crate::error::{Error, Result};

/// Проверяет, что `name` — допустимое имя крейта.
pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 {
        return Err(Error::Init(
            "имя проекта должно быть длиной от 1 до 64 символов".to_string(),
        ));
    }
    let mut chars = name.chars();
    let first = chars.next().expect("непустое имя");
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(Error::Init(format!(
            "имя `{name}` должно начинаться с латинской буквы или `_`"
        )));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || *c == '-' || *c == '_'))
    {
        return Err(Error::Init(format!(
            "недопустимый символ `{bad}` в имени `{name}` (разрешены латинские буквы, цифры, `-`, `_`)"
        )));
    }
    Ok(())
}

/// Целевой каталог проекта из параметров.
pub fn project_dir(options: &InitOptions) -> PathBuf {
    match &options.path {
        Some(path) => path.clone(),
        None => PathBuf::from(&options.name),
    }
}

/// Компоненты без дублей в порядке [`InitComponent::ALL`].
pub(crate) fn normalized_components(components: &[InitComponent]) -> Vec<InitComponent> {
    InitComponent::ALL
        .into_iter()
        .filter(|component| components.contains(component))
        .collect()
}

/// Содержимое `Cargo.toml` нового проекта.
/// Шаблон-заглушка для проекта без `--template`: минимальное окно с
/// приветствием, центрированным в контентной области.
pub(crate) const APP_HTML: &str = r#"<window title="Hello, Light!" width="480" height="320">
    <div width="100%" height="100%" direction="vertical" justify-content="center" align-items="center" padding="16">
        <h1>Hello, Light!</h1>
    </div>
</window>
"#;

/// Содержимое `Cargo.toml` для нового проекта: зависимости `light-fw`,
/// компоненты и фича `dev-mode` (алиас `light-fw/dev-mode`).
pub fn cargo_toml(name: &str, components: &[InitComponent]) -> String {
    let components = normalized_components(components);
    let mut text = format!(
        "[package]\n\
         name = \"{name}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2021\"\n\
         \n\
         [dependencies]\n"
    );

    if components.is_empty() {
        text.push_str(&format!("light-fw = \"{}\"\n", minor_version()));
    } else {
        let features = components
            .iter()
            .map(|component| format!("\"{}\"", component.light_feature()))
            .collect::<Vec<_>>()
            .join(", ");
        let v = minor_version();
        text.push_str(&format!(
            "light-fw = {{ version = \"{v}\", features = [{features}] }}\n"
        ));
        for component in &components {
            text.push_str(&format!("{} = \"{v}\"\n", component.crate_name()));
        }
    }

    // Фича `dev-mode` — алиас для `light-fw/dev-mode` (runtime-templates, hot
    // reload). Необходима для `light dev` и `.cargo/config.toml`.
    text.push_str("\n[features]\ndev-mode = [\"light-fw/dev-mode\"]\n");
    // ТЗ 0.16.1, задача 2: пустой `[workspace]` в самом конце — чтобы проект
    // не «попадал» в чужой workspace, если создан внутри папки с Cargo.toml
    // («current package believes it's in a workspace when it's not»).
    text.push_str("\n[workspace]\n");
    text
}

/// Закомментированный пример формы для проектов с компонентом `form`.
const FORM_EXAMPLE: &str = r#"
// Пример формы (компонент `form`):
//
// #[template("templates/form.html")]
// #[proxy]
// struct SignUp {
//     email: String,
//     agree: bool,
// }
//
// impl SignUp {
//     fn submit(&self) {
//         if self.agree() {
//             println!("email: {}", self.email());
//         }
//     }
// }
//
// templates/form.html:
// <window title="Sign up" width="360" height="240">
//     <div direction="vertical" padding="12">
//         <text v-model="email" placeholder="Email" required />
//         <checkbox v-model="agree">Согласен с условиями</checkbox>
//         <button @click="submit" :disabled="!agree">Отправить</button>
//     </div>
// </window>
"#;

/// Содержимое `src/main.rs` — минимальное приложение с HTML-шаблоном
/// (`templates/app.html`) и пустой прокси-структурой.
pub fn main_rs(components: &[InitComponent]) -> String {
    let mut text = r#"#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use light_fw::prelude::*;

#[template("templates/app.html")]
#[proxy]
struct App {}

fn main() -> light_fw::Result<()> {
    light_fw::run_with_config("light.config.json", App::new())
}
"#
    .to_string();

    if components.contains(&InitComponent::Form) {
        text.push_str(FORM_EXAMPLE);
    }
    text
}

/// ТЗ 0.21.0: `Cargo.toml` headless-проекта. Зависимость только
/// `light-fw-core` с `default-features = false` (нет winit/window), поэтому
/// проект компилируется без GUI и подходит для AI-агентов и serverless-скриптов.
/// `light-fw` (мета-крейт) НЕ используется — это прямой доступ к реактивности.
///
/// Версия `light-fw-core` — текущая минорная версия (`minor_version()`),
/// чтобы порождаемые проекты собирались сразу после `light init`.
///
/// ⚠️ Ограничение до публикации 0.21.0: headless-режим (без winit)
/// появляется только в 0.21.x. В 0.20.x `light-gui` является НЕОПЦИОНАЛЬНОЙ
/// зависимостью `light-fw-core`, поэтому даже с `default-features = false`
/// дерево зависимостей содержит winit: `cargo tree | grep winit` НЕ будет
/// пустым. После публикации 0.21.0 (когда workspace version станет 0.21.x
/// и `light-gui` станет опциональной) `minor_version()` начнёт возвращать
/// `"0.21"` — ограничение исчезнет само, без изменения кода.
///
/// Документация (`AGENTS.md` в проекте, `assets/templates/AGENT.md`) описывает
/// поведение 0.21.x; предупреждение об этом ограничении добавляется
/// отдельным коммитом (Documentation-First: Propose & Approve).
pub fn cargo_toml_headless(name: &str) -> String {
    let fw_core = minor_version();
    format!(
        "[package]\n\
         name = \"{name}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2021\"\n\
         \n\
         [dependencies]\n\
         light-fw-core = {{ version = \"{fw_core}\", default-features = false }}\n\
         \n\
         [workspace]\n"
    )
}

/// ТЗ 0.21.0: `main.rs` headless-проекта. Минимальный пример с `Property`
/// (реактивная ячейка значения) и `watch` (подписка на изменения в стиле
/// `watchEffect` из Vue 3) — без `#[template]`, без `run()`, без GUI.
/// `watch` принимает замыкание без аргументов: каждое чтение `.get()` внутри
/// него регистрируется как зависимость, а при любом изменении читаемых свойств
/// замыкание выполняется заново.
pub const HEADLESS_MAIN: &str = r#"//! Headless Light: реактивность без GUI.
//!
//! Пример `Property` + `watch` в `light-fw-core` (default-features = false).
//! `Property<T>` — реактивная ячейка (аналог `ref` в Vue), `watch(f)` —
//! подписка, которая исполняет `f` один раз, запоминает прочитанные свойства
//! и повторяет `f` при их изменении (аналог `watchEffect`).
//!
//! Здесь обработчик печатает текущее значение счётчика; `set`/`update`
//! уведомляют все зависимые эффекты и запрашивают перерисовку (в headless
//! режиме — просто вызов, без окна).

use light_fw_core::reactive::{watch, Property};

fn main() {
    // Реактивный счётчик.
    let count = Property::new(0i64);

    // Подписка: печатаем новое значение при каждом изменении.
    // Клон `Property` разделяет ту же ячейку (Rc под капотом) — поэтому
    // `move`-замыкание может захватить клон и жить в `Watcher`.
    let _w = watch({
        let count = count.clone();
        move || {
            // любое чтение здесь — зависимость эффекта
            let value = count.get();
            println!("count = {value}");
        }
    });

    // Имитируем изменение (в реальном приложении это будет UI/команда/IO).
    count.set(count.get() + 1);
    count.update(|v| *v += 1);

    // Явно останавливаем подписку (в конце main Watcher::drop тоже вызовет stop).
    println!("done, final count = {}", count.peek());
    std::mem::drop(_w);
}
"#;

// Заголовок `AGENTS.md`: строки с якорями `{{PROJECT_NAME}}`,
// `{{LIGHT_VERSION}}` и `{{COMPONENTS}}`. Подстановка — только через
// `str::replace`/`replacen` (никаких регулярных выражений), см.
// [`render_agents_md`].
pub(crate) const AGENTS_MD_TITLE: &str =
    "# AGENTS.md — инструкции для AI-агента в этом проекте\n\n";
pub(crate) const AGENTS_MD_SUBTITLE: &str = "Проект: **{{PROJECT_NAME}}** · Light Framework **{{LIGHT_VERSION}}** · Компоненты: {{COMPONENTS}}\n";

/// Короткий блок «Структура проекта» для GUI-проектов, добавляемый в конец
/// `AGENTS.md`. `{{LINKME_HINT}}` подставляется `use light_fw_ui as _;`-
/// подсказкой (или пустой строкой).
pub(crate) const PROJECT_STRUCTURE_GUI: &str = r##"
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

{{LINKME_HINT}}
"##;

/// Короткий блок «Структура проекта» для headless-проектов, добавляемый в
/// конец `AGENTS.md`. Перечисляет только файлы, которые реально создаются в
/// headless-проекте (`light-fw-core` с `default-features = false`, пример
/// `Property` + `watch`), — без GUI-файлов.
pub(crate) const PROJECT_STRUCTURE_HEADLESS: &str = r##"
## Структура проекта

| Файл / каталог | Назначение |
|---|---|
| `Cargo.toml` | Манифест: `light-fw-core` с `default-features = false` (без GUI/winit) |
| `src/main.rs` | Точка входа: пример `Property` + `watch` (реактивный счётчик, подписчик печатает новое значение), без `#[template]`/`#[proxy]` |
| `AGENTS.md` | Этот файл: правила агента, быстрый старт, примечание о DevTools, CLI, структура |

В headless-проекте нет GUI: реактивная логика проверяется прямыми вызовами и
выводами `println!` (см. «UI-тестирование через DevTools»).
"##;

/// Примечание о недоступности GUI для headless-проектов: вместо полного
/// DevTools-workflow (GUI) — заголовок `## UI-тестирование через DevTools` с
/// пояснением, что окно, DevTools и Web UI не доступны в этой сборке.
pub(crate) const HEADLESS_DEVTOOLS_NOTE: &str = "## UI-тестирование через DevTools\n\n\
    > Примечание: это **headless**-проект (`light-fw-core` без GUI).\n\
    > Окно, DevTools и Web UI в этой сборке недоступны — тестируйте\n\
    > реактивную логику прямыми вызовами и выводами `println!`.\n\
    > Полный workflow `light dev --agent` + `light devtools` описан\n\
    > в `AGENTS.md` обычных (GUI) проектов Light.";

/// Содержимое `AGENTS.md` нового проекта, собранное на лету из актуальных
/// текстов: заголовок с подстановками → общие правила агента (вырезки из
/// корневого `AGENTS.md`) → быстрый старт (`docs/quickstart.md`) → DevTools
/// (GUI — полный workflow из `agents-devtools.md`, headless — примечание о
/// недоступности GUI) → справочник CLI (`docs/cli.md`) → структура проекта.
///
/// Подстановки: `{{PROJECT_NAME}}` → `name`, `{{LIGHT_VERSION}}` →
/// `LIGHT_DEPENDENCY_VERSION` (та же версия `light-fw`, что в генерируемом
/// `Cargo.toml`), `{{COMPONENTS}}` → короткие имена из `--with` через `, `
/// или «по умолчанию».
///
/// Гарантии: в выводе нет сырых `{{...}}`-маркеров (кроме примеров
/// quickstart/DevTools, например `{{ name }}` — это HTML-интерполяция
/// Light); секции разделены горизонтальной линией; H1 `# Быстрый старт`
/// встречается ровно один раз (он в `quickstart.md`); внутренний комментарий
/// «синхронизировано вручную» не попадает в файл.
pub fn render_agents_md(
    name: &str,
    version: &str,
    components: &[String],
    headless: bool,
) -> String {
    let components_label = if components.is_empty() {
        "по умолчанию".to_string()
    } else {
        components.join(", ")
    };

    let mut out = String::with_capacity(64 * 1024);
    out.push_str(&super::sync::agents_marker(headless));
    out.push('\n');
    out.push_str(AGENTS_MD_TITLE);
    out.push_str(&format!(
        "{}\n",
        AGENTS_MD_SUBTITLE
            .replacen("{{PROJECT_NAME}}", name, 1)
            .replacen("{{LIGHT_VERSION}}", version, 1)
            .replacen("{{COMPONENTS}}", &components_label, 1)
    ));
    out.push_str("\n---\n\n");

    // 1. Общие правила для AI-агента (адаптированные вырезки из корневого
    //    AGENTS.md): доказательства, стоп-и-спроси, обратная совместимость,
    //    паттерны, стиль кода, сборка, отчёт, запрещённые практики.
    out.push_str(AGENTS_CORE_MD.trim_end());
    out.push_str("\n\n---\n\n");

    // 2. Быстрый старт (копия docs/quickstart.md; H1 `# Быстрый старт` уже
    //    в самом файле — дублировать не нужно).
    out.push_str(QUICKSTART_MD);

    // 3. Работа с UI: GUI — полный DevTools-workflow (agents-devtools.md),
    //    headless — примечание о недоступности GUI/DevTools/Web UI.
    out.push_str("\n\n---\n\n");
    if headless {
        out.push_str(HEADLESS_DEVTOOLS_NOTE);
    } else {
        out.push_str(AGENTS_DEVTOOLS_MD.trim_end());
    }

    // 4. Справочник CLI (копия docs/cli.md).
    out.push_str("\n\n---\n\n");
    out.push_str(CLI_MD);

    // 5. Структура проекта (GUI/headless — разные наборы файлов).
    out.push_str("\n\n---\n\n");
    if headless {
        out.push_str(PROJECT_STRUCTURE_HEADLESS);
    } else {
        let linkme_hint = "Если вы подключаете собственные элементы (через `linkme`/plugin-\n\
                         \
                         механизм), добавьте в начало `main.rs`: `use light_fw_ui as _;` —\n\
                         \
                         иначе элементы не регистрируются (известная грабла.";
        out.push_str(&PROJECT_STRUCTURE_GUI.replace("{{LINKME_HINT}}", linkme_hint));
    }
    out
}
