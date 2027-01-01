//! Config scenarios: rbcop must reproduce RuboCop's recorded output (tests/scenarios/*/expected.txt,
//! written by scripts/scenarios.sh) for every cop rbcop implements.

mod common;

use std::collections::BTreeSet;
use std::path::Path;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_rbcop")
}

fn implemented() -> BTreeSet<String> {
    // With each native plugin loaded, so their cops are listed too.
    let mut cops = BTreeSet::new();
    for plugin in [
        "performance",
        "rails",
        "minitest",
        "rspec",
        "thread_safety",
        "sorbet",
        "packaging",
        "rake",
        "graphql",
        "standard_custom",
        "shopify",
        "discourse",
        "i18n",
    ] {
        let config = format!("{}/config/all-cops-{plugin}.yml", env!("CARGO_MANIFEST_DIR"));
        let out = common::command(bin()).args(["--show-cops", "--config", &config]).output().unwrap();
        // `--show-cops` prints RuboCop's YAML; cop names are the unindented keys.
        cops.extend(
            String::from_utf8(out.stdout)
                .unwrap()
                .lines()
                .filter(|l| !l.starts_with([' ', '#']))
                .filter_map(|l| l.strip_suffix(':'))
                .map(String::from),
        );
    }
    cops
}

/// Cop name from an emacs-format line: `path:l:c: C: [Correctable] Cop/Name: message`.
fn cop_of(line: &str) -> Option<&str> {
    // Skip "path:l:c" and the severity letter.
    let rest = &line[line.find(": ")? + 2..];
    let rest = &rest[rest.find(": ")? + 2..];
    let rest = rest.strip_prefix("[Correctable] ").unwrap_or(rest);
    rest.split(':').next()
}

/// A cop that never fires in a recording could report nothing and still match RuboCop everywhere.
#[test]
fn every_cop_has_a_recorded_offense() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut missing = implemented();
    let mut dirs = vec![tests.join("spec_corpus"), tests.join("scenarios")];
    while let Some(dir) = dirs.pop() {
        for path in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "expected") || path.ends_with("expected.txt") {
                for line in String::from_utf8_lossy(&std::fs::read(path).unwrap()).lines() {
                    if let Some(cop) = cop_of(line) {
                        missing.remove(cop);
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "no recorded offense for {missing:?}: add one to tests/scenarios");
}

#[test]
fn config_scenarios_match_rubocop() {
    let cops = implemented();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios");
    let mut failures = Vec::new();
    let mut names: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    for dir in names {
        // These need a plugin or Bundler's gems installed; the Windows job installs few gems.
        const GEMS: &[&str] = &[
            "plugin_class_name_not_required",
            "plugin_internal_affairs",
            "project_index_gems",
            "project_index_gems_missing",
            "require_namespace_feature",
            "require_rubocop_gem",
            "shopify_2x_config",
            "shopify_inherit_gem",
        ];
        if cfg!(windows) && GEMS.iter().any(|g| dir.ends_with(g)) {
            continue;
        }
        let project = dir.join("project");
        let args = std::fs::read_to_string(dir.join("args")).unwrap_or_default();
        let mut cmd = common::command(bin());
        // A scenario's own gem home (`gems/`, a gem the pinned set lacks) comes first on the gem path.
        if dir.join("gems").is_dir() {
            let rest = std::env::var("GEM_PATH").map(|p| format!(":{p}")).unwrap_or_default();
            cmd.env("GEM_PATH", format!("{}{rest}", dir.join("gems").display()));
        }
        let out = cmd
            .args(["--format", "emacs"])
            .args(args.split_whitespace())
            .current_dir(&project)
            .env("PWD", &project)
            .output()
            .unwrap();
        let prefix = format!("{}/", rbcop::config::ruby_path(&project));
        let mut actual: Vec<String> =
            String::from_utf8(out.stdout).unwrap().lines().map(|l| l.replace(&prefix, "")).collect();
        actual.sort();
        let recorded = std::fs::read_to_string(dir.join("expected.txt")).unwrap();
        let mut expected: Vec<String> = recorded
            .lines()
            // Lint/Syntax is not in --show-cops output but rbcop always reports it.
            .filter(|l| cop_of(l).is_some_and(|c| c == "Lint/Syntax" || cops.contains(c)))
            // RuboCop skips Lint/ScriptPermission on Windows, and so does rbcop.
            .filter(|l| !(cfg!(windows) && cop_of(l) == Some("Lint/ScriptPermission")))
            .map(String::from)
            .collect();
        expected.sort();
        // stderr.txt, when recorded, is compared byte for byte (it covers every RuboCop cop).
        // Absolute paths in it are recorded relative to the project, like stdout.
        // The skipped-cops notice (src/cli/fallback.rs) is a deliberate difference, tested in tests/fallback.rs.
        let stderr: String = String::from_utf8_lossy(&out.stderr)
            .replace(&prefix, "")
            .split_inclusive('\n')
            .filter(|l| !l.starts_with("rbcop: not running "))
            .collect();
        if let Ok(err) = std::fs::read_to_string(dir.join("stderr.txt"))
            && err != stderr
        {
            failures.push(format!(
                "{}: stderr differs\n--- rubocop\n{err}\n--- rbcop\n{}",
                dir.file_name().unwrap().to_string_lossy(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        // status is RuboCop's exit status; scripts/scenarios.sh always records it. When the filter
        // above dropped offenses (cops rbcop does not run, e.g. a required Ruby cop with the fallback
        // off), RuboCop's status counts them, so only the file's presence is checked.
        let filtered = expected.len() != recorded.lines().count();
        match std::fs::read_to_string(dir.join("status")) {
            Ok(_) if filtered => {}
            Ok(status) if status.trim().parse::<i32>().ok() == out.status.code() => {}
            Ok(status) => failures.push(format!(
                "{}: exit status {:?}, rubocop {}",
                dir.file_name().unwrap().to_string_lossy(),
                out.status.code(),
                status.trim()
            )),
            Err(_) => failures.push(format!(
                "{}: no status file (record it with scripts/scenarios.sh)",
                dir.file_name().unwrap().to_string_lossy()
            )),
        }
        if actual != expected {
            let missing: Vec<_> = expected.iter().filter(|l| !actual.contains(l)).collect();
            let extra: Vec<_> = actual.iter().filter(|l| !expected.contains(l)).collect();
            failures.push(format!(
                "{}:\n  only in rubocop:\n    {}\n  only in rbcop:\n    {}\n  stderr: {}",
                dir.file_name().unwrap().to_string_lossy(),
                missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n    "),
                extra.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n    "),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
