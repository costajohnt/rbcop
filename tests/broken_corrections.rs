//! `-a`/`-A` never save corrections that leave a syntax error (docs/known-gaps.md).

mod common;

use std::fs;
use std::io::Write;
use std::process::Stdio;

const SOURCE: &str = "# frozen_string_literal: true\n\ndef each\n  register(-> { yield })\nend\n";
const CONFIG: &str = "AllCops:\n  DisabledByDefault: true\n  SuggestExtensions: false\n\
                      Style/ExplicitBlockArgument:\n  Enabled: true\n";

fn project(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rbcop-broken-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".rubocop.yml"), CONFIG).unwrap();
    fs::write(dir.join("a.rb"), SOURCE).unwrap();
    dir
}

#[test]
fn corrections_that_break_the_syntax_are_not_saved() {
    let dir = project("file");
    let run = |keep: bool| {
        let mut cmd = common::command(env!("CARGO_BIN_EXE_rbcop"));
        if !keep {
            cmd.env_remove("RBCOP_TEST_KEEP_BROKEN");
        }
        let out = cmd.current_dir(&dir).args(["--cache", "false", "-a", "--format", "emacs"]).output().unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
    };
    let (status, stdout, stderr) = run(false);
    assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), SOURCE);
    assert_eq!(status, Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("C: [Correctable] Style/ExplicitBlockArgument"), "{stdout}");
    assert!(!stdout.contains("[Corrected]") && !stdout.contains("Lint/Syntax"), "{stdout}");
    assert!(
        stderr.contains("was not saved: it would leave a syntax error (caused by Style/ExplicitBlockArgument)"),
        "{stderr}"
    );
    // What RuboCop does with it: the correction above really breaks the file.
    let (_, stdout, _) = run(true);
    assert!(stdout.contains("Lint/Syntax"), "{stdout}");
    assert_ne!(fs::read_to_string(dir.join("a.rb")).unwrap(), SOURCE);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn stdin_and_diff_keep_the_source_too() {
    let dir = project("stdin");
    let run = |args: &[&str]| {
        let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
            .env_remove("RBCOP_TEST_KEEP_BROKEN")
            .current_dir(&dir)
            .args(["--cache", "false"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // --diff reads no stdin and may be gone already.
        let _ = child.stdin.take().unwrap().write_all(SOURCE.as_bytes());
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    let stdout = run(&["-a", "--stdin", "a.rb"]);
    assert!(stdout.contains("register(-> { yield })") && !stdout.contains("&block"), "{stdout}");
    let stdout = run(&["-a", "--diff"]);
    assert!(!stdout.contains("&block"), "{stdout}");
    assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), SOURCE);
    fs::remove_dir_all(&dir).unwrap();
}

/// RuboCop breaks the line inside the parentheses: again in every pass for the first, into a syntax
/// error for the second (docs/known-gaps.md).
#[test]
fn a_trailing_body_in_parentheses_moves_whole() {
    let dir = project("trailing_body");
    let cases = [
        ("class A; (a)\nend\n", "class A \n  (a)\nend\n"),
        ("def foo; (a; b)\nend\n", "def foo \n  (a; b)\nend\n"),
    ];
    for (source, corrected) in cases {
        fs::write(dir.join("a.rb"), source).unwrap();
        let out = common::command(env!("CARGO_BIN_EXE_rbcop"))
            .current_dir(&dir)
            .args(["--cache", "false", "-a", "a.rb"])
            .args(["--only", "Style/TrailingBodyOnClass,Style/TrailingBodyOnMethodDefinition"])
            .output()
            .unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), corrected, "{out:?}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
