//! Boundary adapter for interactive confirmation prompts.
//!
//! Maps `dialoguer` errors (e.g. non-TTY stdin) to an actionable CLI error
//! naming the non-interactive flag, instead of leaking the raw IO error.

#[cfg(feature = "tui")]
pub(crate) fn confirm(
    prompt: impl Into<String>,
    default: bool,
    yes_hint: &str,
) -> anyhow::Result<bool> {
    let confirmed = dialoguer::Confirm::new()
        .with_prompt(prompt.into())
        .default(default)
        .interact()
        .map_err(|e| anyhow::anyhow!("{e}; используйте {yes_hint} для неинтерактивного режима"))?;
    Ok(confirmed)
}
