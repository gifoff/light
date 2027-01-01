//! Structured stderr logs for source/download/install stages.
//!
//! Stdout JSON/text contracts stay clean: all log lines go to stderr.
//! Format (one line per stage):
//! `source=<kind> crate=<name> bytes=<n> skipped=<bool> stage=<stage> signature=<ok|failed|none> elapsed_ms=<n>`

/// Formats one structured log line (pure, testable).
pub fn format_log_line(
    source: &str,
    crate_name: &str,
    bytes: Option<u64>,
    skipped: bool,
    stage: &str,
    signature: &str,
    elapsed_ms: u64,
) -> String {
    format!(
        "source={source} crate={crate_name} bytes={} skipped={skipped} stage={stage} signature={signature} elapsed_ms={elapsed_ms}",
        bytes
            .map(|b| b.to_string())
            .unwrap_or_else(|| "-".to_string())
    )
}

/// Emits one structured log line to stderr (never to stdout).
pub fn log_stage(
    source: &str,
    crate_name: &str,
    bytes: Option<u64>,
    skipped: bool,
    stage: &str,
    signature: &str,
    elapsed_ms: u64,
) {
    eprintln!(
        "{}",
        format_log_line(
            source, crate_name, bytes, skipped, stage, signature, elapsed_ms
        )
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_line_has_all_fields() {
        let line = format_log_line("store", "demo", Some(42), false, "resolve", "ok", 7);
        assert!(line.contains("source=store"));
        assert!(line.contains("crate=demo"));
        assert!(line.contains("bytes=42"));
        assert!(line.contains("skipped=false"));
        assert!(line.contains("stage=resolve"));
        assert!(line.contains("signature=ok"));
        assert!(line.contains("elapsed_ms=7"));
    }

    #[test]
    fn log_line_unknown_bytes_and_none_signature() {
        let line = format_log_line("crates.io", "x", None, true, "download", "none", 0);
        assert!(line.contains("bytes=-"));
        assert!(line.contains("signature=none"));
        assert!(line.contains("skipped=true"));
    }
}
