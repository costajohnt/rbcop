//! Files whose follow-up `Lint/Syntax` diagnostics after a first syntax error differ from RuboCop
//! 1.92.2's, because rbcop parses with Prism 2.x and RuboCop with Prism 1.9 (docs/known-gaps.md).
//! The first error and its position match RuboCop's; these tests pin rbcop's own output for the
//! rest, so a change to it is a decision. They are not RuboCop recordings (tests/scenarios).

mod common;

use std::fs;
use std::path::Path;

const SUFFIX: &str = " (Using Ruby 3.4 parser; configure using `TargetRubyVersion` parameter, under `AllCops`)";

/// rbcop's emacs output for `file` (tests/prism_followups) in a project of its own, with `args`.
fn run(file: &str, args: &[&str]) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!("rbcop-prism-followups-{}-{file}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Gemfile"), "").unwrap();
    fs::write(
        dir.join(".rubocop.yml"),
        "AllCops:\n  TargetRubyVersion: 3.4\n  NewCops: disable\n  SuggestExtensions: false\n",
    )
    .unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/prism_followups").join(file);
    fs::copy(source, dir.join(file)).unwrap();
    let out = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .args(["-f", "emacs"])
        .args(args)
        .arg(file)
        .current_dir(&dir)
        .output()
        .unwrap();
    let prefix = format!("{}/", rbcop::config::ruby_path(&dir.canonicalize().unwrap()));
    let lines = String::from_utf8(out.stdout).unwrap().lines().map(|l| l.replace(&prefix, "")).collect();
    let _ = fs::remove_dir_all(&dir);
    lines
}

fn syntax(file: &str, positions: &[(&str, &str)]) -> Vec<String> {
    positions.iter().map(|(at, message)| format!("{file}:{at}: F: Lint/Syntax: {message}{SUFFIX}")).collect()
}

#[test]
fn a_block_after_a_parenthesized_receiver_keeps_the_first_error_per_line() {
    // RuboCop reports `unexpected '{', expecting end-of-input` at the same first position of each
    // line; its follow-up on the same line is `expected a => between the hash key and value`.
    let file = "block_argument_parens.rb";
    let expected = syntax(
        file,
        &[
            ("24:16", "unexpected '{', expecting end-of-input"),
            ("24:22", "unexpected '}', expecting end-of-input"),
            ("25:19", "unexpected '{', expecting end-of-input"),
            ("25:25", "unexpected '}', expecting end-of-input"),
            ("26:16", "unexpected '{', expecting end-of-input"),
            ("26:23", "unexpected '}', expecting end-of-input"),
            ("27:16", "unexpected '{', expecting end-of-input"),
            ("27:23", "unexpected '}', expecting end-of-input"),
        ],
    );
    assert_eq!(run(file, &["--only", "Lint/Syntax"]), expected);
}

#[test]
fn a_correction_that_breaks_the_file_keeps_the_first_error_of_the_next_pass() {
    // Lint/AmbiguousRegexpLiteral's correction here yields `.find_each()() { |t| t }`, which RuboCop
    // also writes; Prism 2.x then reports `unexpected token )` where Prism 1.9 reports the hash
    // literal error at the `{`.
    let file = "ambiguous_regexp_block_receiver.rb";
    let cops = "Layout/EndOfLine,Layout/LineLength,Layout/TrailingEmptyLines,Layout/TrailingWhitespace,\
                Style/TrailingBodyOnClass,Layout/IndentationWidth,Lint/AmbiguousRegexpLiteral";
    let mut expected = vec![format!(
        "{file}:1:16: W: [Corrected] Lint/AmbiguousRegexpLiteral: Ambiguous regexp literal. Parenthesize the method \
         arguments if it's surely a regexp literal, or add a whitespace to the right of the `/` if it should be a \
         division."
    )];
    expected.extend(syntax(
        file,
        &[
            ("2:17", "unexpected '(', expecting end-of-input"),
            ("2:18", "unexpected token )"),
            ("2:20", "unexpected token {"),
            ("2:22", "unexpected token |"),
            ("2:28", "unexpected '}', expecting end-of-input"),
        ],
    ));
    assert_eq!(run(file, &["-A", "--only", cops]), expected);
}
