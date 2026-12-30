//! Golden snapshots for generated `AGENTS.md` and the builtin registry
//! (no `insta` — plain `assert_eq!` with first-differing-line diagnostics).

use light_fw_cli_core::init::{LIGHT_DEPENDENCY_VERSION, render_agents_md};
use light_fw_cli_core::registry::ComponentRegistry;

fn normalize(text: &str) -> String {
    // EOL-robust: Windows checkout with core.autocrlf=true gives CRLF
    // goldens; generated output is LF. Normalize both sides, content unchanged.
    text.replace("\r\n", "\n")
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

fn assert_snapshot(expected: &str, actual: &str, label: &str) {
    let expected = normalize(expected);
    let actual = normalize(actual);
    assert!(actual.len() > 1000, "{label}: snapshot too trivial");
    for bad in ["C:\\", "/Users/", "/home/"] {
        assert!(!actual.contains(bad), "{label}: contains local path {bad}");
    }
    assert_eq!(
        actual,
        expected,
        "{label}: {}",
        first_diff(&expected, &actual)
    );
}

#[test]
fn agents_md_snapshots() {
    assert_snapshot(
        include_str!("snapshots/agents/default.md"),
        &render_agents_md("demo", LIGHT_DEPENDENCY_VERSION, &[], false),
        "default",
    );
    assert_snapshot(
        include_str!("snapshots/agents/headless.md"),
        &render_agents_md("demo", LIGHT_DEPENDENCY_VERSION, &[], true),
        "headless",
    );
    assert_snapshot(
        include_str!("snapshots/agents/with-form-validation.md"),
        &render_agents_md(
            "demo",
            LIGHT_DEPENDENCY_VERSION,
            &["form".to_string(), "validation".to_string()],
            false,
        ),
        "with-form-validation",
    );
}

#[test]
fn registry_matches_snapshot() {
    let registry = ComponentRegistry::builtin();
    let mut actual = String::new();
    for component in registry.all() {
        let mut elements = component.provides.elements.clone();
        elements.sort();
        let mut attributes = component.provides.attributes.clone();
        attributes.sort();
        let mut directives = component.provides.directives.clone();
        directives.sort();
        let mut features = component.light_features.clone();
        features.sort();
        actual.push_str(&format!(
            "{} {} {} {}\n  light_features: {}\n  elements: {}\n  attributes: {}\n  directives: {}\n",
            component.name,
            component.latest_version,
            component.core_requirement,
            format!("{:?}", component.kind).to_lowercase(),
            features.join(" "),
            elements.join(" "),
            attributes.join(" "),
            directives.join(" ")
        ));
        for (key, values) in &component.features {
            let mut sorted = values.clone();
            sorted.sort();
            actual.push_str(&format!("  feature {key}: {}\n", sorted.join(" ")));
        }
    }
    let expected = normalize(include_str!("snapshots/registry.txt"));
    let actual = normalize(&actual);
    assert_eq!(actual, expected, "{}", first_diff(&expected, &actual));
}
