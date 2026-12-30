//! Golden snapshots for `light --help` output (no `insta` — plain
//! `assert_eq!` with first-differing-line diagnostics).

use std::process::Command;

fn normalize(text: &str) -> String {
    // EOL-robust: Windows checkout with core.autocrlf=true gives CRLF
    // goldens; actual output is LF. Normalize both sides, content unchanged.
    text.replace("\r\n", "\n")
}

fn run_help(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_light"))
        .args(args)
        .output()
        .expect("run light help");
    assert_eq!(output.status.code(), Some(0), "help exit code");
    let text = String::from_utf8(output.stdout).expect("utf8 help");
    // Only the binary name varies by platform (`light` vs `light.exe`).
    normalize(&text.replace("light.exe", "light"))
}

fn first_diff(expected: &str, actual: &str) -> String {
    for (i, (e, a)) in expected.lines().zip(actual.lines()).enumerate() {
        if e != a {
            return format!(
                "first differing line {}: expected `{e}` actual `{a}`",
                i + 1
            );
        }
    }
    format!(
        "line counts differ: expected {} actual {}",
        expected.lines().count(),
        actual.lines().count()
    )
}

#[test]
fn help_top_level_matches_snapshot() {
    let expected = normalize(include_str!("snapshots/help-top-level.txt"));
    let actual = run_help(&["--help"]);
    assert_eq!(actual, expected, "{}", first_diff(&expected, &actual));
}

#[test]
fn help_subcommands_match_snapshot() {
    let expected = normalize(include_str!("snapshots/help-commands.txt"));
    // Derive the command list from the top-level help (Commands section).
    let top = run_help(&["--help"]);
    let mut commands = Vec::new();
    let mut in_commands = false;
    for line in top.lines() {
        if line == "Commands:" {
            in_commands = true;
            continue;
        }
        if in_commands && line == "Options:" {
            break;
        }
        if in_commands && let Some(name) = line.strip_prefix("  ") {
            commands.push(name.split_whitespace().next().unwrap_or(""));
        }
    }
    assert!(!commands.is_empty(), "no commands parsed from top help");
    let mut actual = String::new();
    for command in &commands {
        actual.push_str(&format!("## {command}\n"));
        let help = if *command == "help" {
            run_help(&["help", "help"])
        } else {
            run_help(&[command, "--help"])
        };
        actual.push_str(help.trim_end());
        actual.push_str("\n\n");
    }
    // Golden ends with a trailing newline; `actual` ends with a blank line.
    assert_eq!(actual, expected, "{}", first_diff(&expected, &actual));
}
