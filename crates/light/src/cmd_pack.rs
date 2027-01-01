//! ТЗ 0.25.0 S3.2: `light pack build|inspect`.

use std::path::PathBuf;

#[derive(clap::Args)]
pub struct PackArgs {
    #[command(subcommand)]
    pub sub: PackSubcommand,
}

#[derive(clap::Subcommand)]
pub enum PackSubcommand {
    /// Build a deterministic signed pack.
    Build(BuildArgs),
    /// Inspect and verify a pack.
    Inspect(InspectArgs),
    /// Generate a new Ed25519 pack signing keypair.
    Keygen(KeygenArgs),
}

#[derive(clap::Args)]
pub struct KeygenArgs {
    /// Output directory for `pack-signing-key.hex` and `pack-signing-key.pub.hex`.
    #[arg(long)]
    pub out_dir: PathBuf,
    /// Overwrite existing key files.
    #[arg(long)]
    pub force: bool,
    /// JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct BuildArgs {
    /// Component name.
    pub component: String,
    /// Source crate directory.
    #[arg(long)]
    pub source_dir: PathBuf,
    /// Component semver version.
    #[arg(long)]
    pub version: String,
    /// Core compatibility requirement.
    #[arg(long)]
    pub light_compat: String,
    /// Output `.lightpack` path.
    #[arg(long)]
    pub out: PathBuf,
    /// Hex 32-byte Ed25519 seed file.
    #[arg(long)]
    pub signing_key: PathBuf,
    /// Comma-separated features.
    #[arg(long)]
    pub features: Option<String>,
    /// Comma-separated tags.
    #[arg(long)]
    pub tags: Option<String>,
    /// Date `YYYY-MM-DD` (default: current UTC date).
    #[arg(long)]
    pub date: Option<String>,
    /// JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct InspectArgs {
    /// Pack file.
    pub path: PathBuf,
    /// Hex 32-byte public key file (else `LIGHT_PACK_PUBKEY` env).
    #[arg(long)]
    pub pubkey: Option<PathBuf>,
    /// Signature file (default `<FILE>.sig`).
    #[arg(long)]
    pub sig: Option<PathBuf>,
    /// JSON output.
    #[arg(long)]
    pub json: bool,
}

#[cfg(feature = "archive")]
mod imp {
    use super::*;
    use light_fw_cli_core::output::{EXIT_ERROR, EXIT_OK, error_json};
    use light_fw_cli_core::pack::{
        build_pack, inspect_pack, pack_code, parse_hex_key, parse_signature,
    };

    fn bytes_to_hex(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    fn split_list(v: Option<String>) -> Vec<String> {
        v.map(|s| {
            s.split(',')
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
    }

    fn fail_json(json: bool, code: &str, msg: &str) -> anyhow::Result<i32> {
        if json {
            println!("{}", error_json(code, msg));
            Ok(EXIT_ERROR)
        } else {
            Err(anyhow::anyhow!("{code}: {msg}"))
        }
    }

    fn map_err(json: bool, e: &light_fw_cli_core::error::Error) -> anyhow::Result<i32> {
        fail_json(json, pack_code(e), &e.to_string())
    }

    pub fn run(args: PackArgs) -> anyhow::Result<i32> {
        match args.sub {
            PackSubcommand::Build(b) => build(b),
            PackSubcommand::Inspect(i) => inspect(i),
            PackSubcommand::Keygen(k) => keygen(k),
        }
    }

    fn keygen(k: KeygenArgs) -> anyhow::Result<i32> {
        #[cfg(not(feature = "signature"))]
        {
            return fail_json(
                k.json,
                "pack_signature_invalid",
                "signature feature not enabled",
            );
        }
        let seed_path = k.out_dir.join("pack-signing-key.hex");
        let pubkey_path = k.out_dir.join("pack-signing-key.pub.hex");
        if !k.force && (seed_path.exists() || pubkey_path.exists()) {
            return fail_json(
                k.json,
                "pack_key_invalid",
                "key files already exist; use --force to overwrite",
            );
        }
        std::fs::create_dir_all(&k.out_dir)
            .map_err(|e| anyhow::anyhow!("cannot create out-dir {}: {e}", k.out_dir.display()))?;
        let (seed, pubkey) = match light_fw_cli_core::pack::signature::generate_keypair() {
            Ok(pair) => pair,
            Err(e) => return map_err(k.json, &e),
        };
        let seed_hex = bytes_to_hex(&seed);
        let pubkey_hex = bytes_to_hex(&pubkey);
        std::fs::write(&seed_path, format!("{seed_hex}\n"))
            .map_err(|e| anyhow::anyhow!("cannot write {}: {e}", seed_path.display()))?;
        std::fs::write(&pubkey_path, format!("{pubkey_hex}\n"))
            .map_err(|e| anyhow::anyhow!("cannot write {}: {e}", pubkey_path.display()))?;
        if k.json {
            let value = serde_json::json!({
                "ok": true,
                "seed_path": seed_path,
                "pubkey_path": pubkey_path,
                "pubkey": pubkey_hex,
            });
            println!("{}", serde_json::to_string(&value)?);
        } else {
            println!("seed: {}", seed_path.display());
            println!("pubkey: {}", pubkey_path.display());
            println!("pubkey hex: {pubkey_hex}");
        }
        Ok(EXIT_OK)
    }

    fn build(b: BuildArgs) -> anyhow::Result<i32> {
        #[cfg(not(feature = "signature"))]
        {
            return fail_json(
                b.json,
                "pack_signature_invalid",
                "signature feature not enabled",
            );
        }
        let version = light_fw_cli_core::semver::Version::parse(&b.version)
            .map_err(|e| anyhow::anyhow!("semver: {e}"))?;
        let compat = light_fw_cli_core::semver::VersionReq::parse(&b.light_compat)
            .map_err(|e| anyhow::anyhow!("semver: {e}"))?;
        let key_text = match std::fs::read_to_string(&b.signing_key) {
            Ok(t) => t,
            Err(e) => {
                return fail_json(
                    b.json,
                    "pack_key_invalid",
                    &format!("cannot read signing key: {e}"),
                );
            }
        };
        let seed = match parse_hex_key(&key_text) {
            Ok(s) => s,
            Err(e) => return map_err(b.json, &e),
        };
        let date = b
            .date
            .clone()
            .unwrap_or_else(light_fw_cli_core::pack::today_utc);
        let result = match build_pack(
            &b.source_dir,
            &b.component,
            version,
            compat,
            split_list(b.features),
            split_list(b.tags),
            &date,
            &b.out,
            &seed,
        ) {
            Ok(r) => r,
            Err(e) => return map_err(b.json, &e),
        };
        if b.json {
            let value = serde_json::json!({
                "ok": true,
                "path": result.path,
                "signature_path": result.signature_path,
                "manifest": result.manifest,
            });
            println!("{}", serde_json::to_string(&value)?);
        } else {
            println!("pack built: {}", result.path.display());
            println!("component: {}", result.manifest.component);
            println!("version: {}", result.manifest.version);
            println!("size: {}", result.manifest.size);
            println!("crates: {}", result.manifest.crates.len());
            println!("signature: {}", result.signature_path.display());
        }
        Ok(EXIT_OK)
    }

    fn inspect(i: InspectArgs) -> anyhow::Result<i32> {
        #[cfg(not(feature = "signature"))]
        {
            return fail_json(
                i.json,
                "pack_signature_invalid",
                "signature feature not enabled",
            );
        }
        let pubkey_path = i
            .pubkey
            .clone()
            .or_else(|| std::env::var("LIGHT_PACK_PUBKEY").ok().map(PathBuf::from));
        let Some(pubkey_path) = pubkey_path else {
            return fail_json(
                i.json,
                "pack_key_invalid",
                "no public key: use --pubkey or LIGHT_PACK_PUBKEY",
            );
        };
        let pubkey_text = match std::fs::read_to_string(&pubkey_path) {
            Ok(t) => t,
            Err(e) => {
                return fail_json(
                    i.json,
                    "pack_key_invalid",
                    &format!("cannot read public key: {e}"),
                );
            }
        };
        let pubkey = match parse_hex_key(&pubkey_text) {
            Ok(k) => k,
            Err(e) => return map_err(i.json, &e),
        };
        let sig_path = i
            .sig
            .clone()
            .unwrap_or_else(|| PathBuf::from(format!("{}.sig", i.path.display())));
        let sig_text = match std::fs::read_to_string(&sig_path) {
            Ok(t) => t,
            Err(e) => {
                return fail_json(
                    i.json,
                    "pack_signature_invalid",
                    &format!("cannot read signature: {e}"),
                );
            }
        };
        let sig = match parse_signature(&sig_text) {
            Ok(s) => s,
            Err(e) => return map_err(i.json, &e),
        };
        let result = match inspect_pack(&i.path, &pubkey, &sig) {
            Ok(r) => r,
            Err(e) => return map_err(i.json, &e),
        };
        if i.json {
            let value = serde_json::json!({
                "ok": true,
                "manifest": result.manifest,
                "signature_verified": result.signature_verified,
                "checksums_verified": result.checksums_verified,
                "compatible": result.compatible,
                "verified": {
                    "signature": result.signature_verified,
                    "checksums": result.checksums_verified,
                    "compatible": result.compatible,
                    "format": result.format,
                },
            });
            println!("{}", serde_json::to_string(&value)?);
        } else {
            println!("pack ok: {}", i.path.display());
            println!("component: {}", result.manifest.component);
            println!("version: {}", result.manifest.version);
            println!("format: {}", result.format);
            println!("signature verified: {}", result.signature_verified);
            println!("checksums verified: {}", result.checksums_verified);
            println!("compatible: {}", result.compatible);
        }
        Ok(EXIT_OK)
    }
}

#[cfg(feature = "archive")]
pub use imp::run;

#[cfg(not(feature = "archive"))]
pub fn run(_args: PackArgs) -> anyhow::Result<i32> {
    Err(anyhow::anyhow!("pack requires the `archive` feature"))
}
