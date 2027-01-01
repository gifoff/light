//! ТЗ 0.25.0 S2.3: справка `light devtools help` (без сети/приложения).

use clap::Args;

/// Аргументы `light devtools help`.
#[derive(Args, Debug)]
pub struct HelpArgs {
    /// Выдать справку в виде JSON (`{"ok":true,"commands":[...],"examples":[...]}`).
    #[arg(long, default_value_t = false)]
    pub json: bool,
}

/// Список подкоманд `light devtools` для `help --json`.
const COMMANDS: &[&str] = &[
    "tree",
    "layout",
    "find",
    "click",
    "dblclick",
    "type",
    "key",
    "state",
    "shot",
    "move",
    "move-leave",
    "mouse-down",
    "mouse-up",
    "mouse-move",
    "wheel",
    "windows",
    "focus",
    "select",
    "set-state",
    "wait",
    "session",
    "help",
];

/// Именованные клавиши `key --named <name>` (точные имена провода).
const NAMED_KEYS: &[&str] = &[
    "Enter",
    "Tab",
    "Escape",
    "Space",
    "Backspace",
    "Delete",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
];

/// Семантические роли `<role>` для `find --role` (таблица `a11y::roles`):
/// точное `role="..."`-имя или каноническая kebab-case роль.
const ROLES: &[&str] = &[
    "window",
    "titlebar",
    "button",
    "checkbox",
    "radio",
    "radio-group",
    "textbox",
    "multiline-textbox",
    "password",
    "combobox",
    "listbox",
    "list-item",
    "tab",
    "tabpanel",
    "switch",
    "link",
    "slider",
    "spinbutton",
    "progressbar",
    "menuitem",
    "treeitem",
    "heading",
    "paragraph",
    "label",
    "image",
    "group",
    "region",
    "alert",
    "dialog",
    "alertdialog",
    "tooltip",
    "status",
    "note",
    "form",
    "figure",
    "term",
    "definition",
    "article",
    "main",
    "navigation",
    "banner",
    "contentinfo",
    "complementary",
    "generic-container",
];

/// Примеры команд (те же строки в `help` и `help --json`).
const EXAMPLES: &[&str] = &[
    "light dev --agent --detach --no-web",
    "light devtools windows --json",
    "light devtools focus 2",
    "light devtools tree --window 2 --json",
    "light devtools find --tag button --text \"+1\" --json",
    "light devtools find --role button --within root --json",
    "light devtools find --key .0.1 --json",
    "light devtools click --key .0.1",
    "light devtools type --key name \"Hello world\"",
    "light devtools key --key .0.1 --named Enter",
    "light devtools select --key city --value msk",
    "light devtools set-state count 3 --json",
    "light devtools state --json",
    "light devtools wait --node .0.1 --timeout-ms 3000 --json",
    "light devtools wait --node .0.1 --absent --timeout-ms 3000",
    "light devtools wait --state count=3 --timeout-ms 3000 --json",
    "light devtools shot --path shots",
    "light devtools session start",
    "light devtools session stop",
];

/// Печатает справку (`--json` — одна JSON-строка, иначе текст).
pub fn print(json: bool) {
    if json {
        let value = serde_json::json!({
            "ok": true,
            "commands": COMMANDS,
            "examples": EXAMPLES,
            "window_flag": "--window <id>",
            "wire_window_prefix": "@<id> <COMMAND>",
            "named_keys": NAMED_KEYS,
            "roles": ROLES,
        });
        println!("{value}");
        return;
    }
    print!("{}", text());
}

/// Человекочитаемый текст справки.
pub fn text() -> String {
    let mut out = String::new();
    out.push_str("light devtools — управление запущенным приложением Light по TCP (порт 9229)\n\n");
    out.push_str(
        "ЗАПУСК\n  light dev --agent --detach --no-web\n  light devtools windows --json\n\n",
    );
    out.push_str("ОКНА\n  windows [--json]                 список окон: id, active, rect\n  focus <id> [--json]              сделать окно активным\n  --window <id>                    цель для любой команды (до или после подкоманды)\n  Провод: префикс `@<id> ` перед командой, например `@2 TREE`, `@2 SET_STATE count 1`.\n\n");
    out.push_str("ПОИСК\n  find --tag <t> --text <s> --attr k=v [--attr ...]\n       --role <role> --key <key> --within <key> [--json]\n  --within ограничивает поиск поддеревом узла (включая сам узел).\n  --role: атрибут role=\"...\" или семантическая роль по a11y-таблице.\n\n");
    out.push_str("ДЕЙСТВИЯ\n  click --key <key> | dblclick --key <key>\n  type --key <key> <text...>\n  key --key <key> --named <Key> | key --key <key> <Key>\n  select --key <select-key> --value <option-value>\n  set-state <field> <json>\n  wheel --key <key> --dx <px> --dy <px>\n  mouse-down/mouse-up --key <key> [--button left|right|middle]\n  move/move-leave/mouse-move --key <key>\n  Все действия поддерживают --window <id> и --port <p>.\n\n");
    out.push_str("ОЖИДАНИЕ\n  wait --node <key> [--absent] [--timeout-ms N] [--interval-ms N]\n  wait --state <field>=<json> [--timeout-ms N] [--interval-ms N]\n  Условия взаимоисключающие; таймаут 5000 мс, интервал 100 мс.\n  Таймаут: exit 1, error.code = devtools_wait_timeout.\n\n");
    out.push_str("СНИМКИ И СЕССИИ\n  tree | layout | state | shot [--path <dir|file.png>]\n  session start | session stop (recorder в .light/agent-sessions/)\n\n");
    out.push_str("ВЫВОД И ОШИБКИ\n  --json: машиночитаемый вывод; ошибки — {\"ok\":false,\"error\":{\"code\",\"message\"}} в stdout, exit 1.\n  Коды: devtools_not_running, devtools_foreign_peer, devtools_protocol_unsupported,\n          devtools_bad_args, devtools_bad_response, devtools_not_found, devtools_unknown_window,\n          devtools_wait_timeout, devtools_io.\n\n");
    out.push_str("ИМЕНОВАННЫЕ КЛАВИШИ (key --named)\n  ");
    out.push_str(&NAMED_KEYS.join(", "));
    out.push_str("\n\nРОЛИ (find --role)\n  ");
    out.push_str(&ROLES.join(", "));
    out.push_str("\n\nПОДКОМАНДЫ\n  ");
    out.push_str(&COMMANDS.join(", "));
    out.push_str("\n\nПРИМЕРЫ\n");
    for example in EXAMPLES {
        out.push_str("  ");
        out.push_str(example);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Справка содержит ключевые команды/примеры и все подкоманды.
    #[test]
    fn help_text_lists_commands_and_examples() {
        let body = text();
        for needle in [
            "windows",
            "focus",
            "--window",
            "find",
            "--role",
            "--within",
            "wait --node",
            "wait --state",
            "select --key",
            "set-state",
            "key --named",
            "session start",
            "devtools_wait_timeout",
            "light dev --agent --detach --no-web",
            "Enter",
            "ArrowUp",
        ] {
            assert!(body.contains(needle), "справка без `{needle}`:\n{body}");
        }
        assert_eq!(COMMANDS.len(), {
            let mut sorted = COMMANDS.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            sorted.len()
        });
    }
}
