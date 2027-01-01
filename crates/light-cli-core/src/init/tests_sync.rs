#[cfg(test)]
mod tests {
    use crate::init::config::LIGHT_DEPENDENCY_VERSION;
    use crate::init::generate::render_agents_md;
    use crate::init::sync::{
        AgentsMdStatus, agents_marker, agents_md_status, agents_template_hash, update_agents,
    };
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("light-fw-cli-sync-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_agents(dir: &std::path::Path, content: &str) {
        std::fs::write(dir.join("AGENTS.md"), content).expect("write AGENTS.md");
    }

    #[test]
    fn marker_first_line_format_and_hash_stable() {
        let rendered = render_agents_md("app", LIGHT_DEPENDENCY_VERSION, &[], false);
        let first = rendered.lines().next().expect("first line");
        assert!(
            first.starts_with("<!-- light:agents format=1 mode=gui template="),
            "marker: {first}"
        );
        assert!(first.ends_with(" -->"), "marker: {first}");
        let hash = agents_template_hash();
        assert_eq!(hash.len(), 16);
        assert!(
            hash.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert!(first.contains(&hash));
        assert_eq!(agents_marker(false), first);
        assert_eq!(agents_template_hash(), agents_template_hash());
        // Headless differs only in mode, hash is same.
        let headless = render_agents_md("app", LIGHT_DEPENDENCY_VERSION, &[], true);
        let h_first = headless.lines().next().expect("headless first line");
        assert!(h_first.contains("mode=headless"), "{h_first}");
        assert!(h_first.contains(&hash), "{h_first}");
        assert_ne!(first, h_first);
    }

    #[test]
    fn status_cases() {
        let dir = temp_dir("status");
        assert_eq!(
            agents_md_status(&dir).expect("missing"),
            AgentsMdStatus::MissingFile
        );
        write_agents(
            &dir,
            &render_agents_md("app", LIGHT_DEPENDENCY_VERSION, &[], false),
        );
        assert_eq!(
            agents_md_status(&dir).expect("fresh"),
            AgentsMdStatus::UpToDate
        );
        // Missing marker: strip first line.
        let stripped = render_agents_md("app", LIGHT_DEPENDENCY_VERSION, &[], false)
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join("\n");
        write_agents(&dir, &stripped);
        assert_eq!(
            agents_md_status(&dir).expect("no marker"),
            AgentsMdStatus::MissingMarker
        );
        // Invalid marker.
        write_agents(
            &dir,
            "<!-- light:agents format=x mode=gui template=zz -->\n# x\n",
        );
        assert_eq!(
            agents_md_status(&dir).expect("invalid"),
            AgentsMdStatus::InvalidMarker
        );
        // Synthetic template mismatch: flip first hex digit.
        let rendered = render_agents_md("app", LIGHT_DEPENDENCY_VERSION, &[], false);
        let first = rendered.lines().next().unwrap().to_string();
        let hash = agents_template_hash();
        let flipped = if hash.starts_with('0') { "1" } else { "0" };
        let bad_hash = flipped.to_string() + &hash[1..];
        let replacement =
            first.replace(&format!("template={hash}"), &format!("template={bad_hash}"));
        assert_ne!(replacement, first);
        write_agents(&dir, &format!("{replacement}{}", &rendered[first.len()..]));
        assert_eq!(
            agents_md_status(&dir).expect("mismatch"),
            AgentsMdStatus::OutdatedTemplate
        );
    }

    #[test]
    fn update_preserves_gui_and_headless() {
        for headless in [false, true] {
            let dir = temp_dir(if headless { "upd-headless" } else { "upd-gui" });
            std::fs::write(dir.join("Cargo.toml"), "keep").expect("cargo");
            let rendered = render_agents_md(
                "my-app",
                LIGHT_DEPENDENCY_VERSION,
                &["form".to_string(), "validation".to_string()],
                headless,
            );
            write_agents(&dir, &rendered);
            // Corrupt marker hash (body/header intact) to force update.
            let first = rendered.lines().next().unwrap().to_string();
            let hash = agents_template_hash();
            let flipped = if hash.starts_with('0') { "1" } else { "0" };
            let bad_hash = flipped.to_string() + &hash[1..];
            let corrupted = first
                .replace(&format!("template={hash}"), &format!("template={bad_hash}"))
                + &rendered[first.len()..];
            write_agents(&dir, &corrupted);
            let report = update_agents(&dir).expect("update");
            assert!(report.updated, "should update");
            assert_eq!(report.status_before, AgentsMdStatus::OutdatedTemplate);
            let after = std::fs::read_to_string(dir.join("AGENTS.md")).expect("read after");
            assert!(after.contains("**my-app**"));
            assert!(after.contains(&format!("Light Framework **{LIGHT_DEPENDENCY_VERSION}**")));
            assert!(after.contains("form, validation"));
            let expected_mode = if headless {
                "mode=headless"
            } else {
                "mode=gui"
            };
            assert!(after.lines().next().unwrap().contains(expected_mode));
            assert_eq!(
                std::fs::read_to_string(dir.join("Cargo.toml")).unwrap(),
                "keep"
            );
            // Idempotent.
            let second = update_agents(&dir).expect("second update");
            assert!(!second.updated);
            assert_eq!(second.status_before, AgentsMdStatus::UpToDate);
        }
    }

    #[test]
    fn update_missing_marker_old_file() {
        let dir = temp_dir("old-no-marker");
        let rendered = render_agents_md("old-app", LIGHT_DEPENDENCY_VERSION, &[], true);
        let stripped = rendered.lines().skip(1).collect::<Vec<_>>().join("\n");
        write_agents(&dir, &stripped);
        let report = update_agents(&dir).expect("update old");
        assert!(report.updated);
        assert_eq!(report.status_before, AgentsMdStatus::MissingMarker);
        let after = std::fs::read_to_string(dir.join("AGENTS.md")).expect("read");
        assert!(after.lines().next().unwrap().contains("mode=headless"));
        assert!(after.contains("**old-app**"));
        assert!(after.contains("Компоненты: по умолчанию"));
    }

    #[test]
    fn update_errors_on_missing_and_malformed_header() {
        let dir = temp_dir("missing-file");
        assert!(update_agents(&dir).is_err());
        write_agents(&dir, "# no header\n");
        assert!(update_agents(&dir).is_err());
    }
}
