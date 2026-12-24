//! Line endings and path spellings that differ between platforms (#770): CRLF sources keep the
//! offsets and corrections of their LF form, and on Windows a path argument written with
//! backslashes is the same file, reported with forward slashes as Ruby's File.expand_path spells it.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbcop-eol-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("lib")).unwrap();
    let dir = dir.canonicalize().unwrap();
    fs::write(dir.join("Gemfile"), "").unwrap();
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  SuggestExtensions: false\n").unwrap();
    dir
}

fn rbcop(dir: &Path, args: &[&str]) -> Output {
    common::command(env!("CARGO_BIN_EXE_rbcop"))
        .env_remove("RBCOP_TEST_LF")
        .args(["--cache", "false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

const SPACING: &[&str] = &["--only", "Layout/ExtraSpacing,Layout/SpaceAroundOperators", "-f", "s"];

/// A CRLF file reports the columns of its LF form, and -a writes the platform's line endings, as RuboCop does.
#[test]
fn crlf_source_offsets_and_autocorrect() {
    let dir = scratch("crlf");
    fs::write(dir.join("lib/m.rb"), "x  =  1\r\ny = 2\r\n").unwrap();
    let out = rbcop(&dir, SPACING);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("== lib/m.rb ==\nC:  1:  2: [Correctable] Layout/"), "{stdout}");
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    let mut args = vec!["-a"];
    args.extend(SPACING);
    let out = rbcop(&dir, &args);
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        fs::read_to_string(dir.join("lib/m.rb")).unwrap(),
        if cfg!(windows) { "x = 1\r\ny = 2\r\n" } else { "x = 1\ny = 2\n" }
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Layout/EndOfLine's `native` style is CRLF on Windows and LF elsewhere.
#[test]
fn native_end_of_line_follows_the_platform() {
    let dir = scratch("native");
    fs::write(dir.join("lib/lf.rb"), "x = 1\n").unwrap();
    fs::write(dir.join("lib/crlf.rb"), "x = 1\r\n").unwrap();
    let out = rbcop(&dir, &["--only", "Layout/EndOfLine", "-f", "e"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (file, message) = if cfg!(windows) { ("lf.rb", "missing") } else { ("crlf.rb", "detected") };
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(
        stdout.contains(&format!("lib/{file}:1:1: C: Layout/EndOfLine: Carriage return character {message}.")),
        "{stdout}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// `lib\m.rb` on Windows is `lib/m.rb`: inspected once, reported with forward slashes, and the
/// Exclude globs match the walked paths.
#[cfg(windows)]
#[test]
fn backslash_path_argument_on_windows() {
    let dir = scratch("backslash");
    fs::write(dir.join("lib/m.rb"), "x  =  1\n").unwrap();
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  SuggestExtensions: false\n  Exclude:\n    - 'lib/skip.rb'\n")
        .unwrap();
    fs::write(dir.join("lib/skip.rb"), "x  =  1\n").unwrap();
    fs::create_dir(dir.join("lib/.hidden")).unwrap();
    fs::write(dir.join("lib/.hidden/h.rb"), "x  =  1\n").unwrap();
    let mut args: Vec<&str> = SPACING.to_vec();
    args.extend(["lib\\m.rb", "lib/m.rb"]);
    let out = rbcop(&dir, &args);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.matches("== lib/m.rb ==").count(), 1, "{stdout}");
    assert!(!stdout.contains('\\'), "{stdout}");
    // The directory walk: the Exclude glob matches the Windows path.
    let out = rbcop(&dir, SPACING);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("== lib/m.rb =="), "{stdout}");
    assert!(!stdout.contains("skip.rb"), "{stdout}");
    // A file below a hidden directory is not a target.
    assert!(!stdout.contains("h.rb"), "{stdout}");
    let _ = fs::remove_dir_all(&dir);
}
