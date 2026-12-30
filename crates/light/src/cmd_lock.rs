use std::path::PathBuf;

use light_fw_cli_core::lockfile::{Lockfile, diff};

/// Аргументы команды `light lock`.
#[derive(clap::Args)]
pub struct LockArgs {
    /// Каталог проекта (содержит `Cargo.toml`).
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Показать изменения и не писать файл.
    #[arg(long, conflicts_with = "check")]
    pub dry_run: bool,

    /// Проверить `light.lock` без записи (v2, Cargo.toml/Cargo.lock/store).
    #[arg(long, conflicts_with = "dry_run")]
    pub check: bool,

    /// JSON-вывод для `--check` (аддитивно).
    #[arg(long)]
    pub json: bool,
}

/// Генерирует или обновляет `light.lock` (или проверяет при `--check`).
pub fn run(args: LockArgs) -> anyhow::Result<i32> {
    if args.check {
        let store_root = light_fw_cli_core::lockfile::default_store_root_opt();
        let issues =
            light_fw_cli_core::lockfile::verify_project_lock(&args.path, store_root.as_deref());
        let version = Lockfile::read(&args.path).ok().map(|l| l.version);
        let components = Lockfile::read(&args.path)
            .map(|l| l.components.len())
            .unwrap_or(0);
        if issues.is_empty() {
            if args.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "version": version.unwrap_or(2),
                        "components": components,
                    })
                );
            } else {
                println!("light.lock актуален ({} компонентов)", components);
            }
            return Ok(0);
        }
        let first = &issues[0];
        if args.json {
            println!(
                "{}",
                serde_json::json!({
                    "ok": false,
                    "error": {
                        "code": first.code,
                        "message": first.message,
                    },
                    "version": version,
                    "issues": issues,
                })
            );
        } else {
            for issue in &issues {
                println!("[{}] {}\n  → {}", issue.code, issue.message, issue.action);
            }
        }
        return Ok(1);
    }

    let expected = Lockfile::from_project(&args.path)?;
    let existing = if Lockfile::path_in(&args.path).is_file() {
        Some(Lockfile::read(&args.path)?)
    } else {
        None
    };

    match &existing {
        Some(current) => {
            let changes = diff(current, &expected);
            if changes.is_empty() && current.core == expected.core {
                println!(
                    "light.lock актуален ({} компонентов)",
                    expected.components.len()
                );
                return Ok(0);
            }
            println!("Изменения light.lock:");
            print!("{}", changes.to_text());
            if current.core != expected.core {
                println!("  ~ light-fw-core: {} → {}", current.core, expected.core);
            }
        }
        None => {
            println!(
                "light.lock отсутствует, будет создан ({} компонентов)",
                expected.components.len()
            );
        }
    }

    if args.dry_run {
        println!("(dry-run: файл не записан)");
        return Ok(0);
    }

    expected.write(&args.path)?;
    println!(
        "✓ light.lock обновлён ({} компонентов)",
        expected.components.len()
    );
    Ok(0)
}
