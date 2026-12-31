//! scripts/port-custom-cops (docs/porting-custom-cops.md) on the project in tests/port_custom_cops:
//! scaffold.sh writes the crate in tests/port_custom_cops/expected, and parity.sh compares that
//! project's Ruby cops with examples/custom_cops.rs, which has two of them in Rust.
#![cfg(unix)]

/// The scaffolded main.rs, so the skeleton is known to compile.
#[allow(dead_code)]
#[path = "port_custom_cops/expected/src/main.rs"]
mod skeleton;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// RuboCop is there; without it the test is skipped, except where CI says it must run.
fn rubocop_runs() -> bool {
    let version = format!("{}\n", rbcop::config::RUBOCOP_VERSION);
    let runs = Command::new("rubocop").arg("-v").output().is_ok_and(|o| o.stdout == version.as_bytes());
    if !runs {
        assert!(std::env::var_os("RBCOP_REQUIRE_RUBOCOP").is_none(), "RuboCop does not run");
        eprintln!("skipped: RuboCop {} is not on PATH", version.trim());
    }
    runs
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The files under `dir`, relative to it.
fn files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap().map(Result::unwrap) {
            match entry.file_type().unwrap().is_dir() {
                true => walk(&entry.path(), root, out),
                false => out.push(entry.path().strip_prefix(root).unwrap().to_path_buf()),
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Exit status, stdout and stderr of a script here, with only what it needs in its environment.
fn script(name: &str, home: &Path, args: &[&Path], cops: Option<&str>) -> (i32, String, String) {
    let mut cmd = Command::new("sh");
    cmd.arg(Path::new(ROOT).join("scripts/port-custom-cops").join(name)).args(args).args(cops);
    for var in ["RUBOCOP", "RBCOP_PATH", "CRATE", "OUT", "RUBOCOP_CACHE_ROOT", "XDG_CONFIG_HOME", "BUNDLE_GEMFILE"] {
        cmd.env_remove(var);
    }
    let out = cmd.env("HOME", home).output().unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code().unwrap(), text(&out.stdout), text(&out.stderr))
}

/// A copy of the project in a directory `acme`, whose plugin is therefore `rubocop-acme`, as in
/// examples/custom_cops.rs, and the crate scaffolded inside it.
fn scaffolded(name: &str) -> (PathBuf, PathBuf) {
    let home = std::env::temp_dir().join(format!("rbcop-port-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let project = home.join("acme");
    copy(&Path::new(ROOT).join("tests/port_custom_cops/project"), &project);
    let krate = project.join("tools/rbcop");
    let (status, _, err) = script("scaffold.sh", &home, &[&project, &krate], None);
    assert_eq!(status, 0, "{err}");
    assert!(err.contains("stub     Acme/NoSleep (cops/acme.rb:7)"), "{err}");
    assert!(err.contains("blocked  Style/Loud (cops/loud.rb:7)"), "{err}");
    (project, krate)
}

fn parity(project: &Path, krate: &Path, cops: Option<&str>) -> (i32, String) {
    // `cargo test` builds the example next to the test's own directory (tests/custom_cops.rs).
    let deps = std::env::current_exe().unwrap();
    let example = deps.parent().unwrap().parent().unwrap().join("examples/custom_cops");
    let bin = krate.join("custom_cops");
    fs::copy(example, &bin).unwrap();
    let (status, out, err) = script("parity.sh", project.parent().unwrap(), &[project, &bin], cops);
    (status, out + &err)
}

#[test]
fn scaffold_writes_the_expected_crate() {
    if !rubocop_runs() {
        return;
    }
    let (project, krate) = scaffolded("scaffold");
    let expected = Path::new(ROOT).join("tests/port_custom_cops/expected");
    // Cargo.toml has this release's version, so it is not among the expected files.
    let mut names = files(&expected);
    names.push("Cargo.toml".into());
    names.sort();
    assert_eq!(files(&krate), names);
    for name in files(&expected) {
        let read = |dir: &Path| fs::read_to_string(dir.join(&name)).unwrap();
        assert_eq!(read(&krate), read(&expected), "{}", name.display());
    }
    let cargo = fs::read_to_string(krate.join("Cargo.toml")).unwrap();
    assert!(cargo.contains(&format!("rbcop = \"={}\"\n", env!("CARGO_PKG_VERSION"))), "{cargo}");
    // The project is as it was, and a crate already there is not overwritten.
    let config = |dir: &Path| fs::read_to_string(dir.join(".rubocop.yml")).unwrap();
    assert_eq!(config(&project), config(&Path::new(ROOT).join("tests/port_custom_cops/project")));
    let (status, _, err) = script("scaffold.sh", project.parent().unwrap(), &[&project, &krate], None);
    assert!(status == 1 && err.contains("is not empty"), "{err}");
}

#[test]
fn parity_passes_ports_that_match() {
    if !rubocop_runs() {
        return;
    }
    let (project, krate) = scaffolded("match");
    let (status, out) = parity(&project, &krate, None);
    assert_eq!(status, 0, "{out}");
    let line = |cop: &str| {
        let line = out.lines().find(|l| l.starts_with(cop)).unwrap_or_else(|| panic!("{cop}: {out}"));
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let none = "differences 0 (json 0, emacs 0, -a 0, -A 0)";
    assert_eq!(line("Acme/NoSleep"), format!("Acme/NoSleep run by binary offenses 2 {none}"));
    assert_eq!(line("Acme/NotPorted"), format!("Acme/NotPorted run by RuboCop offenses 1 {none}"));
    // One is in its own source.
    assert_eq!(line("Style/Loud"), format!("Style/Loud run by RuboCop offenses 2 {none}"));
    assert_eq!(line("Acme/CommentLength"), format!("Acme/CommentLength run by binary offenses 0 {none} not exercised"));
    assert!(out.contains("nothing is proved): Acme/CommentLength\ndifferences: 0\n"), "{out}");
}

#[test]
fn parity_fails_a_port_that_differs() {
    if !rubocop_runs() {
        return;
    }
    let (project, krate) = scaffolded("differ");
    let ruby = project.join("cops/acme.rb");
    let text = fs::read_to_string(&ruby).unwrap();
    // Another correction, then another message. RuboCop runs Style/Loud next to the port, and must not
    // run the Ruby class of the ported cop too: the difference would not show.
    let other = text.replace("node.loc.selector, replacement)", "node.loc.selector, 'rest')");
    assert_ne!(other, text);
    fs::write(&ruby, other).unwrap();
    let (status, out) = parity(&project, &krate, Some("Acme/NoSleep"));
    assert_eq!(status, 1, "{out}");
    assert!(out.contains("-A: 1 files with offenses, 1 written differently\n  test/a_test.rb"), "{out}");
    fs::write(&ruby, text.replace(", not `sleep`.", ".")).unwrap();
    let (status, out) = parity(&project, &krate, Some("Acme/NoSleep"));
    assert_eq!(status, 1, "{out}");
    assert!(out.contains("(json 4, emacs 4, -a 4, -A 4)"), "{out}");
}
