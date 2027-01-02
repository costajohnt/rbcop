//! Files below Ruby 3.0 whose follow-up `Lint/Syntax` diagnostics differ from RuboCop's, because
//! Prism 2.x rejects the `do` block of a command in an endless method's body and recovers from it
//! with another tree (docs/known-gaps.md). The first error and its position match RuboCop's; this
//! pins rbcop's own output for the rest, so a change to it is a decision. Not a RuboCop recording.
//! Also the valid code RuboCop fails on with Prism 2.3.

mod common;

use std::fs;
use std::path::Path;

#[test]
fn a_command_with_a_do_block_in_an_endless_method_keeps_the_first_error() {
    let dir = std::env::temp_dir().join(format!("rbcop-prism-followups-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Gemfile"), "").unwrap();
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  TargetRubyVersion: 2.7\n  SuggestExtensions: false\n").unwrap();
    let inputs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/prism_followups");
    for entry in fs::read_dir(inputs).unwrap() {
        let path = entry.unwrap().path();
        fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
    }
    let out = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .args(["-f", "emacs", "--only", "Lint/Syntax"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let prefix = format!("{}/", rbcop::config::ruby_path(&dir.canonicalize().unwrap()));
    let suffix = " (Using Ruby 2.7 parser; configure using `TargetRubyVersion` parameter, under `AllCops`)";
    let mut lines: Vec<String> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| l.replace(&prefix, "").replace(suffix, "").replace(": F: Lint/Syntax: unexpected token", ""))
        .collect();
    lines.sort();
    let _ = fs::remove_dir_all(&dir);
    // RuboCop's follow-up is `unexpected token $end` at the end of every one of these files.
    assert_eq!(
        lines,
        [
            "endless_command_do.rb:1:10 tEQL",
            "endless_command_do_chain.rb:1:10 tEQL",
            "endless_command_do_receiver.rb:1:10 tEQL",
            "endless_command_do_receiver.rb:1:23 kDO_BLOCK",
            "endless_return_command_do.rb:1:10 tEQL",
            "endless_return_command_do.rb:1:25 kDO_BLOCK",
            "endless_super_do.rb:1:10 tEQL",
        ]
    );
}

#[test]
fn an_implicit_it_passed_by_name_is_inspected() {
    let dir = std::env::temp_dir().join(format!("rbcop-prism-implicit-it-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Gemfile"), "").unwrap();
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  TargetRubyVersion: 3.4\n  SuggestExtensions: false\n").unwrap();
    fs::write(dir.join("a.rb"), "foo { bar(it:) }\nputs \"a\"\n").unwrap();
    let out = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .args(["-f", "emacs", "--only", "Lint/Syntax,Style/StringLiterals"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.contains("a.rb:2:6: C: [Correctable] Style/StringLiterals:"), "{stdout}");
}
