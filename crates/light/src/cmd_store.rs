//! ТЗ 0.25.0 S3.3: `light store list|verify|clean|path`.

use std::path::PathBuf;

#[derive(clap::Args)]
pub struct StoreArgs {
    #[command(subcommand)]
    pub sub: StoreSubcommand,
}

#[derive(clap::Subcommand)]
pub enum StoreSubcommand {
    /// Print resolved store root.
    Path(PathArgs),
    /// List stored entries.
    List(ListArgs),
    /// Verify stored entries.
    Verify(VerifyArgs),
    /// Remove tmp/orphans.
    Clean(CleanArgs),
}

#[derive(clap::Args)]
pub struct PathArgs {
    /// JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct ListArgs {
    /// JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct VerifyArgs {
    /// Hex 32-byte public key file (else `LIGHT_PACK_PUBKEY` env).
    #[arg(long)]
    pub pubkey: Option<PathBuf>,
    /// JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct CleanArgs {
    /// Report what would be removed without mutation.
    #[arg(long)]
    pub dry_run: bool,
    /// JSON output.
    #[arg(long)]
    pub json: bool,
}

#[cfg(feature = "archive")]
mod imp {
    use super::*;
    use light_fw_cli_core::output::{EXIT_ERROR, EXIT_OK, error_json};
    use light_fw_cli_core::store::{Store, default_store_root, store_code};

    fn fail_json(json: bool, code: &str, msg: &str) -> anyhow::Result<i32> {
        if json {
            println!("{}", error_json(code, msg));
            Ok(EXIT_ERROR)
        } else {
            Err(anyhow::anyhow!("{code}: {msg}"))
        }
    }

    fn map_err(json: bool, e: &light_fw_cli_core::error::Error) -> anyhow::Result<i32> {
        fail_json(json, store_code(e), &e.to_string())
    }

    fn open_store(json: bool) -> anyhow::Result<Store> {
        match default_store_root() {
            Ok((root, _)) => Ok(Store::open(root)),
            Err(e) => {
                if json {
                    println!("{}", error_json(store_code(&e), &e.to_string()));
                }
                Err(anyhow::anyhow!("{e}"))
            }
        }
    }

    pub fn run(args: StoreArgs) -> anyhow::Result<i32> {
        match args.sub {
            StoreSubcommand::Path(p) => path(p),
            StoreSubcommand::List(l) => list(l),
            StoreSubcommand::Verify(v) => verify(v),
            StoreSubcommand::Clean(c) => clean(c),
        }
    }

    fn path(p: PathArgs) -> anyhow::Result<i32> {
        let (root, source) = match default_store_root() {
            Ok(v) => v,
            Err(e) => return map_err(p.json, &e),
        };
        if p.json {
            println!(
                "{}",
                serde_json::json!({
                    "ok": true,
                    "path": root,
                    "source": source.as_str(),
                })
            );
        } else {
            println!("store root: {}", root.display());
            println!("source: {}", source.as_str());
        }
        Ok(EXIT_OK)
    }

    fn list(l: ListArgs) -> anyhow::Result<i32> {
        let store = open_store(l.json)?;
        let entries = match store.list() {
            Ok(v) => v,
            Err(e) => return map_err(l.json, &e),
        };
        if l.json {
            println!(
                "{}",
                serde_json::json!({ "ok": true, "root": store.root, "entries": entries })
            );
        } else {
            for e in &entries {
                println!(
                    "{} {} pack_sha256={}",
                    e.manifest.component, e.manifest.version, e.pack_sha256
                );
            }
        }
        Ok(EXIT_OK)
    }

    fn verify(v: VerifyArgs) -> anyhow::Result<i32> {
        let pubkey: Option<Vec<u8>> = if let Some(path) = v
            .pubkey
            .clone()
            .or_else(|| std::env::var("LIGHT_PACK_PUBKEY").ok().map(PathBuf::from))
        {
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    return fail_json(
                        v.json,
                        "pack_key_invalid",
                        &format!("cannot read public key: {e}"),
                    );
                }
            };
            match light_fw_cli_core::pack::parse_hex_key(&text) {
                Ok(k) => Some(k.to_vec()),
                Err(e) => return map_err(v.json, &e),
            }
        } else {
            None
        };
        let store = open_store(v.json)?;
        let report = match store.verify(pubkey.as_deref()) {
            Ok(r) => r,
            Err(e) => return map_err(v.json, &e),
        };
        if v.json {
            println!("{}", serde_json::to_string(&report)?);
            return Ok(if report.ok { EXIT_OK } else { EXIT_ERROR });
        }
        println!("checked: {} ok: {}", report.checked, report.ok);
        for issue in &report.issues {
            println!(
                "{}: {} {}",
                issue.code,
                issue.entry.as_deref().unwrap_or("-"),
                issue.message
            );
        }
        Ok(if report.ok { EXIT_OK } else { EXIT_ERROR })
    }

    fn clean(c: CleanArgs) -> anyhow::Result<i32> {
        let store = open_store(c.json)?;
        let report = match store.clean(c.dry_run) {
            Ok(r) => r,
            Err(e) => return map_err(c.json, &e),
        };
        if c.json {
            println!("{}", serde_json::to_string(&report)?);
        } else {
            println!(
                "removed: {} freed_bytes: {} dry_run: {}",
                report.removed.len(),
                report.freed_bytes,
                report.dry_run
            );
            for r in &report.removed {
                println!("{} {} {}", r.kind, r.path.display(), r.bytes);
            }
        }
        Ok(EXIT_OK)
    }
}

#[cfg(feature = "archive")]
pub use imp::run;

#[cfg(not(feature = "archive"))]
pub fn run(_args: StoreArgs) -> anyhow::Result<i32> {
    Err(anyhow::anyhow!("store requires the `archive` feature"))
}
