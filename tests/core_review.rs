//! Regressions from the core infrastructure review: file I/O, discovery and config edge cases the
//! corpora do not reach. Expected behaviour is RuboCop 1.91's unless a test says otherwise.

mod common;

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Output;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbcop-core-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // Physical path, as the binary reports it (/tmp is a symlink on macOS).
    let dir = dir.canonicalize().unwrap();
    fs::write(dir.join("Gemfile"), "").unwrap();
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\n").unwrap();
    dir
}

fn rbcop(dir: &Path, args: &[&str]) -> Output {
    common::command(env!("CARGO_BIN_EXE_rbcop")).args(args).current_dir(dir).output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

const SPACING: &[&str] = &["--only", "Layout/ExtraSpacing,Layout/SpaceAroundOperators", "-f", "e"];

#[cfg(unix)] // symlinks, Unix modes or euid
fn root() -> bool {
    // SAFETY: no preconditions.
    unsafe { libc::geteuid() == 0 }
}

/// -a rewrites through a temporary file and a rename, yet keeps what RuboCop's in-place write
/// keeps: the mode, a symlink (its target is corrected), a hard link (both names see the new
/// content); line endings come out as LF, as RuboCop writes them. No temporary file is left.
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn autocorrect_write_keeps_mode_symlinks_and_hard_links() {
    let dir = scratch("write");
    fs::write(dir.join("m.rb"), "x  =  1\r\n").unwrap();
    fs::set_permissions(dir.join("m.rb"), fs::Permissions::from_mode(0o751)).unwrap();
    fs::write(dir.join("target.rb"), "x  =  1\n").unwrap();
    symlink("target.rb", dir.join("link.rb")).unwrap();
    fs::write(dir.join("h.rb"), "x  =  1\n").unwrap();
    fs::hard_link(dir.join("h.rb"), dir.join("h2.rb")).unwrap();
    let mut args = vec!["-a"];
    args.extend(SPACING);
    args.extend(["m.rb", "link.rb", "h.rb"]);
    let out = rbcop(&dir, &args);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(fs::read_to_string(dir.join("m.rb")).unwrap(), "x = 1\n");
    assert_eq!(fs::metadata(dir.join("m.rb")).unwrap().mode() & 0o7777, 0o751);
    assert!(fs::symlink_metadata(dir.join("link.rb")).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(dir.join("target.rb")).unwrap(), "x = 1\n");
    assert_eq!(fs::read_to_string(dir.join("h2.rb")).unwrap(), "x = 1\n");
    assert_eq!(fs::metadata(dir.join("h.rb")).unwrap().nlink(), 2);
    let leftovers: Vec<_> =
        fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("rbcop-")).collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let _ = fs::remove_dir_all(&dir);
}

/// A file -a cannot write (or read) is an error that ends the run with status 2, as RuboCop's
/// Errno::EACCES does; its offenses are not reported as corrected, and the file is unchanged even
/// though its directory is writable.
#[cfg(unix)] // Unix modes or shell-script stubs
#[test]
fn autocorrect_unwritable_or_unreadable_file_is_an_error() {
    if root() {
        return;
    }
    let dir = scratch("eacces");
    for (name, mode) in [("ro.rb", 0o444), ("wo.rb", 0o200), ("none.rb", 0o000)] {
        fs::write(dir.join(name), "x  =  1\n").unwrap();
        fs::set_permissions(dir.join(name), fs::Permissions::from_mode(mode)).unwrap();
        for autocorrect in [true, false] {
            let mut args = if autocorrect { vec!["-a"] } else { vec![] };
            args.extend(SPACING);
            args.push(name);
            let out = rbcop(&dir, &args);
            if !autocorrect && name == "ro.rb" {
                assert_eq!(out.status.code(), Some(1), "{name}");
                continue;
            }
            assert_eq!(out.status.code(), Some(2), "{name} -a={autocorrect}");
            assert_eq!(
                text(&out.stderr).trim(),
                format!("Permission denied @ rb_sysopen - {}", rbcop::config::ruby_path(&dir.join(name))),
                "{name} -a={autocorrect}"
            );
            assert!(!text(&out.stdout).contains("Corrected"), "{name}");
        }
        fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), "x  =  1\n", "{name}");
    }
    // The run stops there: a later file is not corrected either.
    fs::write(dir.join("later.rb"), "x  =  1\n").unwrap();
    fs::set_permissions(dir.join("ro.rb"), fs::Permissions::from_mode(0o444)).unwrap();
    let mut args = vec!["-a"];
    args.extend(SPACING);
    args.extend(["ro.rb", "later.rb"]);
    assert_eq!(rbcop(&dir, &args).status.code(), Some(2));
    assert_eq!(fs::read_to_string(dir.join("later.rb")).unwrap(), "x  =  1\n");
    let _ = fs::remove_dir_all(&dir);
}

/// A run that stops on a read, -a write or formatter write error raises out of Runner#run, so
/// ExecuteRunner#display_summary prints neither the warning nor the error summary, and a file the
/// run never reached prints no cop error (#720). RuboCop 1.92.2's output, recorded.
#[cfg(unix)] // Unix modes or shell-script stubs
#[test]
fn stopped_run_prints_no_summaries() {
    if root() {
        return;
    }
    let setup = |name: &str| {
        let dir = scratch(name);
        fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\nStyle/GuardClause:\n  MinBodyLength: 0\n")
            .unwrap();
        fs::write(dir.join("a.rb"), "def f\n  if x\n    y\n  end\nend\nz = 1  \n").unwrap();
        fs::write(dir.join("b.rb"), "def g\n  if x\n    y\n  end\nend\n").unwrap();
        dir
    };
    let args = |extra: &[&'static str]| {
        let mut a = vec!["--only", "Style/GuardClause,Layout/TrailingWhitespace", "-f", "progress"];
        a.extend(extra);
        a.extend(["a.rb", "b.rb"]);
        a
    };
    let cop_error = |dir: &Path, f: &str| {
        // Without RuboCop's backtrace hint (docs/known-gaps.md).
        format!(
            "An error occurred while Style/GuardClause cop was inspecting {}:1:0.\n",
            rbcop::config::ruby_path(&dir.join(f))
        )
    };
    let check = |dir: &Path, out: Output, stdout: &str, stderr: String| {
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), stdout);
        assert_eq!(text(&out.stderr), stderr);
        let _ = fs::remove_dir_all(dir);
    };
    let nothing = "Inspecting 2 files\n\n\n0 files inspected, no offenses detected\n";

    // -a cannot write a.rb (each correcting iteration raises the cop error).
    let dir = setup("stop-write");
    fs::set_permissions(dir.join("a.rb"), fs::Permissions::from_mode(0o444)).unwrap();
    let out = rbcop(&dir, &args(&["-a"]));
    let denied = format!("Permission denied @ rb_sysopen - {}\n", rbcop::config::ruby_path(&dir.join("a.rb")));
    check(&dir, out, nothing, format!("{0}{0}{denied}", cop_error(&dir, "a.rb")));

    // b.rb cannot be read: a.rb is reported, then the run stops.
    let dir = setup("stop-read");
    fs::set_permissions(dir.join("b.rb"), fs::Permissions::from_mode(0o000)).unwrap();
    let out = rbcop(&dir, &args(&[]));
    let stdout = "Inspecting 2 files\nC\n\nOffenses:\n\na.rb:6:6: C: [Correctable] Layout/TrailingWhitespace: \
                  Trailing whitespace detected.\nz = 1  \n     ^^\n\n1 file inspected, 1 offense detected, 1 offense \
                  autocorrectable\n";
    let denied = format!("Permission denied @ rb_sysopen - {}\n", rbcop::config::ruby_path(&dir.join("b.rb")));
    check(&dir, out, stdout, format!("{}{denied}", cop_error(&dir, "a.rb")));

    // The formatter's output cannot be written. Ruby buffers the -o file and fails at its final
    // flush (`fptr_finalize_flush`, after b.rb); rbcop writes unbuffered and stops at the first
    // write after a.rb (docs/known-gaps.md). Either way, no summary.
    if Path::new("/dev/full").exists() {
        let dir = setup("stop-format");
        let out = rbcop(&dir, &args(&["-o", "/dev/full"]));
        let full = "No space left on device @ rb_sys_fail_on_write - /dev/full\n";
        check(&dir, out, "", format!("{}{full}", cop_error(&dir, "a.rb")));
    }
}

/// Cop errors raised on the parallel workers all reach the summary: each worker hands a file's
/// errors to the reporting loop (#720).
#[test]
fn parallel_cop_errors_all_reach_the_summary() {
    let dir = scratch("parallel-errors");
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\nStyle/GuardClause:\n  MinBodyLength: 0\n")
        .unwrap();
    for i in 0..40 {
        fs::write(dir.join(format!("f{i}.rb")), "def f\n  if x\n    y\n  end\nend\n").unwrap();
    }
    let out = rbcop(&dir, &["--only", "Style/GuardClause", "-f", "e"]);
    assert!(text(&out.stderr).contains("\n40 errors occurred:\n"), "{}", text(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

/// A file -a refuses to correct (it resolves outside the project) is inspected twice; only the
/// inspection it is reported from counts its cop errors for the summary (#720).
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn refused_autocorrect_counts_cop_errors_once() {
    let dir = scratch("refused-errors");
    let outside = scratch("refused-errors-outside");
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\nStyle/GuardClause:\n  MinBodyLength: 0\n")
        .unwrap();
    fs::write(outside.join("o.rb"), "def f\n  if x\n    y\n  end\nend\nz = 1  \n").unwrap();
    symlink(outside.join("o.rb"), dir.join("l.rb")).unwrap();
    let args = ["--only", "Style/GuardClause,Layout/TrailingWhitespace", "-f", "e"];
    let plain = rbcop(&dir, &args);
    let out = rbcop(&dir, &[&["-a"], &args[..]].concat());
    let real = outside.join("o.rb").canonicalize().unwrap();
    let warning = format!(
        "rbcop: not autocorrecting l.rb: it resolves to {}, outside the project\n",
        rbcop::config::ruby_path(&real)
    );
    assert!(text(&plain.stderr).contains("\n1 error occurred:\n"), "{}", text(&plain.stderr));
    assert_eq!(text(&out.stderr), format!("{warning}{}", text(&plain.stderr)));
    assert_eq!(text(&out.stdout), text(&plain.stdout));
    assert_eq!(out.status.code(), plain.status.code());
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

/// `-F -a` stops at the first failing file: files after it are neither reported nor corrected.
#[test]
fn fail_fast_autocorrect_leaves_later_files_alone() {
    let dir = scratch("failfast");
    fs::write(dir.join("a.rb"), "x  =  1\nbegin; rescue Exception; end\n").unwrap();
    fs::write(dir.join("b.rb"), "y  =  2\n").unwrap();
    let out =
        rbcop(&dir, &["-F", "-a", "--only", "Layout/ExtraSpacing,Lint/RescueException", "-f", "e", "a.rb", "b.rb"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!text(&out.stdout).contains("b.rb"));
    assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), "x = 1\nbegin; rescue Exception; end\n");
    assert_eq!(fs::read_to_string(dir.join("b.rb")).unwrap(), "y  =  2\n");
    let _ = fs::remove_dir_all(&dir);
}

/// One file given twice (through a symlink) is corrected once, in order: the second path sees the
/// corrected file and has nothing to report.
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn autocorrect_same_file_twice_is_sequential() {
    let dir = scratch("twice");
    fs::write(dir.join("real.rb"), "z  =  3\n").unwrap();
    symlink("real.rb", dir.join("link.rb")).unwrap();
    let mut args = vec!["-a"];
    args.extend(SPACING);
    args.extend(["link.rb", "real.rb"]);
    let out = rbcop(&dir, &args);
    let stdout = text(&out.stdout);
    assert_eq!(stdout.lines().filter(|l| l.contains("link.rb:")).count(), 3, "{stdout}");
    assert!(!stdout.contains("real.rb:"), "{stdout}");
    assert_eq!(fs::read_to_string(dir.join("real.rb")).unwrap(), "z = 3\n");
    let _ = fs::remove_dir_all(&dir);
}

/// A source that is not valid UTF-8 (and names no other encoding) gets only Lint/Syntax, even when
/// the bad bytes are after `__END__`; a magic comment naming another encoding makes it valid.
#[test]
fn invalid_utf8_is_a_syntax_error() {
    let dir = scratch("utf8");
    fs::write(dir.join("bad.rb"), b"x  =  1\n__END__\n\xff\n").unwrap();
    fs::write(dir.join("latin.rb"), b"# encoding: iso-8859-1\nx  =  \"\xe9\"\n").unwrap();
    for autocorrect in [false, true] {
        let mut args = if autocorrect { vec!["-a"] } else { vec![] };
        args.extend(["--only", "Layout/ExtraSpacing", "-f", "e", "bad.rb", "latin.rb"]);
        let out = rbcop(&dir, &args);
        let stdout = text(&out.stdout);
        let bad: Vec<_> = stdout.lines().filter(|l| l.contains("bad.rb")).collect();
        assert_eq!(
            bad,
            [format!("{}/bad.rb:1:1: F: Lint/Syntax: Invalid byte sequence in utf-8.", rbcop::config::ruby_path(&dir))]
        );
        assert!(stdout.contains("latin.rb:2:2: C:"), "{stdout}");
    }
    assert_eq!(fs::read(dir.join("bad.rb")).unwrap(), b"x  =  1\n__END__\n\xff\n");
    let _ = fs::remove_dir_all(&dir);
}

/// A magic comment naming no encoding: RuboCop refuses the file, so -A must not rewrite it (#246).
#[test]
fn unknown_encoding_name_is_not_corrected() {
    let dir = scratch("unknown_encoding");
    let src = b"# encoding: utf-8names = Array.new\nx = 1\n";
    fs::write(dir.join("t.rb"), src).unwrap();
    let out = rbcop(&dir, &["-A", "--force-default-config", "-f", "e", "t.rb"]);
    let want =
        format!("{}/t.rb:1:1: F: Lint/Syntax: Unknown encoding name - utf-8names.\n", rbcop::config::ruby_path(&dir));
    assert_eq!(text(&out.stdout).lines().next().map(|l| format!("{l}\n")), Some(want));
    assert_eq!(fs::read(dir.join("t.rb")).unwrap(), src);
    let _ = fs::remove_dir_all(&dir);
}

/// An inherit_from cycle is reported as an error (RuboCop overflows its stack; rbcop used to abort).
#[test]
fn inherit_from_cycle_is_an_error() {
    let dir = scratch("cycle");
    fs::write(dir.join(".rubocop.yml"), "inherit_from: b.yml\n").unwrap();
    fs::write(dir.join("b.yml"), "inherit_from: c.yml\n").unwrap();
    fs::write(dir.join("c.yml"), "inherit_from: b.yml\n").unwrap();
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    let out = rbcop(&dir, &["a.rb"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("inherit_from cycle"), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

/// inherit_from accepts globs: Dir.glob from the working directory, each match then taken
/// relative to the inheriting file (a later entry still wins over an earlier one).
#[test]
fn inherit_from_glob() {
    let dir = scratch("glob");
    fs::create_dir_all(dir.join("cfg")).unwrap();
    fs::write(dir.join(".rubocop.yml"), "inherit_from:\n  - cfg/*.yml\n  - other.yml\nAllCops:\n  NewCops: disable\n")
        .unwrap();
    fs::write(dir.join("cfg/one.yml"), "Style/StringLiterals:\n  EnforcedStyle: double_quotes\n").unwrap();
    fs::write(dir.join("cfg/two.yml"), "Layout/LineLength:\n  Max: 5\n").unwrap();
    fs::write(dir.join("other.yml"), "Layout/LineLength:\n  Max: 7\n").unwrap();
    fs::write(dir.join("a.rb"), "x = 'a'\n").unwrap();
    let out = rbcop(&dir, &["--only", "Layout/LineLength,Style/StringLiterals", "-f", "e", "a.rb"]);
    assert_eq!(text(&out.stderr), "");
    let stdout = text(&out.stdout);
    assert!(stdout.contains("Style/StringLiterals: Prefer double-quoted"), "{stdout}");
    assert!(!stdout.contains("LineLength"), "{stdout}");
    let _ = fs::remove_dir_all(&dir);
}

/// Directory walks keep symlinked files and follow symlinked directories, except into an excluded
/// directory or a loop.
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn target_finder_follows_symlinks() {
    let dir = scratch("symlinks");
    let outside = scratch("symlinks-outside");
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\n  Exclude:\n    - excl/**/*\n").unwrap();
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::create_dir_all(dir.join("excl")).unwrap();
    fs::create_dir_all(outside.join("deep")).unwrap();
    fs::write(dir.join("lib/a.rb"), "").unwrap();
    fs::write(dir.join("excl/e.rb"), "").unwrap();
    fs::write(outside.join("o.rb"), "").unwrap();
    fs::write(outside.join("deep/d.rb"), "").unwrap();
    symlink(outside.join("o.rb"), dir.join("lib/link.rb")).unwrap();
    symlink(&outside, dir.join("linkdir")).unwrap();
    symlink("..", dir.join("lib/loop")).unwrap();
    symlink("excl", dir.join("exlink")).unwrap();
    let out = rbcop(&dir, &["-L"]);
    let mut listed: Vec<&str> =
        std::str::from_utf8(&out.stdout).unwrap().lines().filter(|l| l.ends_with(".rb")).collect();
    listed.sort();
    assert_eq!(listed, ["lib/a.rb", "lib/link.rb", "linkdir/deep/d.rb", "linkdir/o.rb"]);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

/// A cycle through two symlinked directories is entered once, not expanded until ELOOP, and a
/// deep directory tree is walked without recursion.
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn target_finder_stops_at_symlink_cycles_and_survives_deep_trees() {
    let dir = scratch("cycles");
    fs::create_dir_all(dir.join("d1")).unwrap();
    fs::create_dir_all(dir.join("d2")).unwrap();
    symlink("../d2", dir.join("d1/to2")).unwrap();
    symlink("../d1", dir.join("d2/to1")).unwrap();
    fs::write(dir.join("d1/a.rb"), "").unwrap();
    let mut deep = dir.join("deep");
    for _ in 0..400 {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("z.rb"), "").unwrap();
    let out = rbcop(&dir, &["-L"]);
    let listed: Vec<&str> = std::str::from_utf8(&out.stdout).unwrap().lines().filter(|l| l.ends_with(".rb")).collect();
    assert_eq!(listed.len(), 3, "{listed:?}");
    assert!(listed.contains(&"d1/a.rb") && listed.contains(&"d2/to1/a.rb"), "{listed:?}");
    assert!(listed.iter().any(|l| l.ends_with("/d/z.rb")));
    let _ = fs::remove_dir_all(&dir);
}

/// The temporary file behind an atomic -a write never has a wider mode than the file it replaces,
/// and a pre-existing symlink at a temp-like name is not followed.
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn autocorrect_temp_file_does_not_widen_access() {
    let dir = scratch("tmpmode");
    fs::write(dir.join("secret.rb"), "x  =  1\n").unwrap();
    fs::set_permissions(dir.join("secret.rb"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(dir.join("victim"), "keep\n").unwrap();
    symlink("victim", dir.join(format!(".secret.rb.rbcop-{}-0.tmp", std::process::id()))).unwrap();
    let mut args = vec!["-a"];
    args.extend(SPACING);
    args.push("secret.rb");
    assert_eq!(rbcop(&dir, &args).status.code(), Some(0));
    assert_eq!(fs::metadata(dir.join("secret.rb")).unwrap().mode() & 0o777, 0o600);
    assert_eq!(fs::read_to_string(dir.join("victim")).unwrap(), "keep\n");
    let _ = fs::remove_dir_all(&dir);
}

/// TargetRubyVersion sources (.ruby-version, a lone gemspec) are searched up to `/`, not only up to
/// the project root.
#[test]
fn target_ruby_found_above_project_root() {
    let top = scratch("target-ruby");
    fs::remove_file(top.join("Gemfile")).unwrap();
    fs::write(top.join(".ruby-version"), "3.1.2\n").unwrap();
    let proj = top.join("proj");
    fs::create_dir_all(&proj).unwrap();
    fs::write(proj.join("Gemfile"), "").unwrap();
    let out = rbcop(&proj, &["-V"]);
    assert!(text(&out.stdout).contains("analyzing as Ruby 3.1,"), "{}", text(&out.stdout));
    let _ = fs::remove_dir_all(&top);
}

/// `-V` lists the loaded plugins under the version line (#662): `plugins:` in load order, then the
/// other `require:`d `rubocop-*` gems sorted. Lines recorded with RuboCop 1.91.0.
#[test]
fn verbose_version_lists_plugins() {
    let dir = scratch("verbose-version");
    let cases: &[(&str, &str)] = &[
        ("", ""),
        ("plugins:\n  - rubocop-performance\n", "  - rubocop-performance 1.27.0\n"),
        (
            "plugins:\n  - rubocop-rspec\n  - rubocop-performance\n  - rubocop-rails\n  - rubocop-minitest\n  - \
             rubocop-capybara\n  - rubocop-factory_bot\n  - rubocop-rspec_rails\n",
            "  - rubocop-rspec 3.12.0\n  - rubocop-performance 1.27.0\n  - rubocop-rails 2.38.0\n  - rubocop-minitest \
             0.42.1\n  - rubocop-capybara 3.1.0\n  - rubocop-factory_bot 2.28.0\n  - rubocop-rspec_rails 2.34.0\n",
        ),
        // A plugin-capable `require:` loads as a plugin but is listed as a feature: sorted.
        (
            "require:\n  - rubocop-rails\n  - rubocop-performance\n",
            "  - rubocop-performance 1.27.0\n  - rubocop-rails 2.38.0\n",
        ),
        (
            "plugins:\n  - rubocop-rails\nrequire:\n  - rubocop-performance\n  - rubocop-rails\n",
            "  - rubocop-rails 2.38.0\n  - rubocop-performance 1.27.0\n",
        ),
    ];
    for (config, plugins) in cases {
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        let out = text(&rbcop(&dir, &["-V"]).stdout);
        let (first, rest) = out.split_once('\n').unwrap();
        assert!(first.starts_with("1.93.0 (using "), "{out}");
        assert_eq!(rest, *plugins, "{config}");
    }
    // A plugin rbcop does not implement is listed at its installed version.
    let gems = dir.join("gems");
    fs::create_dir_all(gems.join("specifications")).unwrap();
    fs::create_dir_all(gems.join("gems/rubocop-fake-0.1.0/lib")).unwrap();
    fs::write(gems.join("gems/rubocop-fake-0.1.0/lib/rubocop-fake.rb"), "").unwrap();
    fs::write(
        gems.join("specifications/rubocop-fake-0.1.0.gemspec"),
        "Gem::Specification.new { |s| s.name = 'rubocop-fake'; s.version = '0.1.0'; \
         s.metadata = { 'default_lint_roller_plugin' => 'RuboCop::Fake::Plugin' } }\n",
    )
    .unwrap();
    fs::write(dir.join(".rubocop.yml"), "plugins:\n  - rubocop-fake\n  - rubocop-performance\n").unwrap();
    let out = common::command(env!("CARGO_BIN_EXE_rbcop")).env("GEM_PATH", &gems).arg("-V").current_dir(&dir).output();
    let out = text(&out.unwrap().stdout);
    // Without a ruby on PATH the gem cannot be found.
    if out.contains("rubocop-fake") {
        assert_eq!(out.split_once('\n').unwrap().1, "  - rubocop-fake 0.1.0\n  - rubocop-performance 1.27.0\n");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// RuboCop 1.92.2 (ConfigurationIntegrator#warn_about_obsolete_config): obsolete keys in a
/// plugin's own config/default.yml warn once, naming the plugin, whatever their severity, and the
/// run goes on. The renamed cop's config no longer warns against the user's file. Recorded from
/// RuboCop 1.92.2 with the same gem layout.
#[test]
fn obsolete_plugin_config_warns_naming_the_plugin() {
    let dir = scratch("stale-plugin");
    let gem = dir.join("gems/gems/rubocop-stale-0.1.0");
    fs::create_dir_all(dir.join("gems/specifications")).unwrap();
    fs::create_dir_all(gem.join("lib/rubocop/stale")).unwrap();
    fs::create_dir_all(gem.join("config")).unwrap();
    fs::write(gem.join("lib/rubocop-stale.rb"), "require_relative 'rubocop/stale/plugin'\n").unwrap();
    fs::write(
        gem.join("lib/rubocop/stale/plugin.rb"),
        "require 'lint_roller'\nmodule RuboCop\n  module Stale\n    class Plugin < LintRoller::Plugin\n      \
         def about = LintRoller::About.new(name: 'rubocop-stale', version: '0.1.0', homepage: 'x', description: 'x')\n      \
         def supported?(context) = context.engine == :rubocop\n      \
         def rules(_context) = LintRoller::Rules.new(type: :path, config_format: :rubocop, \
         value: Pathname.new(__dir__).join('../../../config/default.yml'))\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(
        gem.join("config/default.yml"),
        "Naming/PredicateName:\n  Enabled: true\nLayout/LineLength:\n  IgnoredPatterns: ['x']\n\
         Style/MethodMissing:\n  Enabled: true\n",
    )
    .unwrap();
    fs::write(
        dir.join("gems/specifications/rubocop-stale-0.1.0.gemspec"),
        "Gem::Specification.new { |s| s.name = 'rubocop-stale'; s.version = '0.1.0'; \
         s.metadata = { 'default_lint_roller_plugin' => 'RuboCop::Stale::Plugin' } }\n",
    )
    .unwrap();
    fs::write(dir.join(".rubocop.yml"), "plugins:\n  - rubocop-stale\nAllCops:\n  NewCops: disable\n").unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nx = 1\n").unwrap();
    let out = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .env("GEM_PATH", dir.join("gems"))
        .args(["--cache", "false", "--only", "Lint/UselessAssignment", "--format", "emacs", "a.rb"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
    // Without a ruby on PATH the gem cannot be found.
    if stderr.contains("cannot load such file") {
        return;
    }
    let shown = "gems/gems/rubocop-stale-0.1.0/config/default.yml";
    assert_eq!(
        stderr,
        format!(
            "Warning: obsolete configuration found in the `rubocop-stale` plugin:\n\
             The `Naming/PredicateName` cop has been renamed to `Naming/PredicatePrefix`.\n\
             (obsolete configuration found in {shown}, please update it)\n\
             The `Style/MethodMissing` cop has been split into `Style/MethodMissingSuper` and \
             `Style/MissingRespondToMissing`.\n\
             (obsolete configuration found in {shown}, please update it)\n\
             obsolete parameter `IgnoredPatterns` (for `Layout/LineLength`) found in {shown}\n\
             `IgnoredPatterns` has been renamed to `AllowedPatterns`.\n"
        )
    );
    assert!(
        stdout.ends_with("a.rb:3:1: W: [Correctable] Lint/UselessAssignment: Useless assignment to variable - `x`.\n"),
        "{stdout}"
    );
    assert_eq!(out.status.code(), Some(1));
}

/// A failed write to an -o file (here a file size limit) fails the run like RuboCop's raise,
/// instead of leaving a truncated report behind a normal exit status.
#[cfg(unix)] // RLIMIT_FSIZE
#[test]
fn output_file_write_failure_is_an_error() {
    use std::os::unix::process::CommandExt;
    let dir = scratch("efbig");
    fs::write(dir.join("big.rb"), "x  =  1\n".repeat(3000)).unwrap();
    let mut cmd = common::command(env!("CARGO_BIN_EXE_rbcop"));
    cmd.args(["--only", "Layout/ExtraSpacing", "-f", "e", "-o", "out.txt", "big.rb"]).current_dir(&dir);
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            let limit = libc::rlimit { rlim_cur: 8192, rlim_max: 8192 };
            libc::setrlimit(libc::RLIMIT_FSIZE, &limit);
            Ok(())
        });
    }
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("File too large @ rb_sys_fail_on_write - out.txt"), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

/// The `.rubocop` arguments file is split like Shellwords: inside double quotes a backslash only
/// escapes `$ \` " \\` and newline, and an unterminated quote is an error.
#[test]
fn arguments_file_shellwords() {
    let dir = scratch("shellwords");
    fs::write(dir.join(".rubocop"), "-c \"my\\cfg.yml\"\n").unwrap();
    let out = rbcop(&dir, &["x.rb"]);
    // A backslash is a path separator on Windows.
    let sep = if cfg!(windows) { "/" } else { "\\" };
    assert!(
        text(&out.stderr).contains(&format!("{}/my{sep}cfg.yml", rbcop::config::ruby_path(&dir))),
        "{}",
        text(&out.stderr)
    );
    fs::write(dir.join(".rubocop"), "-c \"my.yml\n").unwrap();
    let out = rbcop(&dir, &["x.rb"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("Unmatched quote"), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

/// Directory targets come out in Ruby String order (bytes of the whole path), as TargetFinder's
/// `sort_by!(&:itself)`: `lib/foo-baz.rb` < `lib/foo.rb` < `lib/foo/bar.rb`.
#[test]
fn directory_targets_sort_as_strings() {
    let dir = scratch("order");
    fs::create_dir_all(dir.join("lib/foo")).unwrap();
    for f in ["lib/foo.rb", "lib/foo/bar.rb", "lib/foo-baz.rb"] {
        fs::write(dir.join(f), "x = 1\n").unwrap();
    }
    let out = rbcop(&dir, &["-L"]);
    assert_eq!(text(&out.stdout), "Gemfile\nlib/foo-baz.rb\nlib/foo.rb\nlib/foo/bar.rb\n");
    let _ = fs::remove_dir_all(&dir);
}

/// `--stdin -a/-A` with nothing corrected echoes the source bytes unchanged after the separator,
/// as RuboCop does, even when they are not UTF-8 (an editor replaces its buffer with this output).
#[test]
fn stdin_autocorrect_echoes_original_bytes() {
    use std::io::Write;
    use std::process::Stdio;
    let dir = scratch("stdin-bytes");
    let src: &[u8] = b"x = \"\xff\"\nputs x\n";
    for mode in ["-a", "-A"] {
        let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
            .args(["-f", "s", mode, "--stdin", "invalid.rb"])
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(src).unwrap();
        let out = child.wait_with_output().unwrap();
        let sep = b"====================\n";
        let at = out.stdout.windows(sep.len()).position(|w| w == sep).expect("separator");
        assert_eq!(&out.stdout[at + sep.len()..], src, "{mode}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #923: a one-character range on a multibyte character is that character, and one byte in a binary
/// source. JSON as RuboCop 1.93.0 prints it; -A inserts before the whole character.
#[test]
fn one_character_ranges_on_multibyte_characters() {
    let dir = scratch("one-character");
    let styles = "Layout/EmptyLinesAroundClassBody:\n  EnforcedStyle: empty_lines\nLayout/SpaceInsideParens:\n  EnforcedStyle: space\n";
    fs::write(dir.join(".rubocop.yml"), styles).unwrap();
    let cases = [
        ("Layout/EmptyLineAfterMagicComment", "é = 1\n", 2, 1, "\né = 1\n"),
        ("Layout/EmptyLinesAroundClassBody", "class A\né\n\nend\n", 3, 1, "class A\n\né\n\nend\n"),
        ("Layout/SpaceInsideParens", "a(é )\n", 2, 3, "a( é )\n"),
    ];
    for encoding in ["ascii-8bit", "utf-8"] {
        for (cop, body, line, column, corrected) in cases {
            fs::write(dir.join("a.rb"), format!("# encoding: {encoding}\n{body}")).unwrap();
            let out = text(&rbcop(&dir, &["--only", cop, "-f", "j", "a.rb"]).stdout);
            let want = format!(r#""last_line":{line},"last_column":{column},"length":1,"#);
            assert!(out.contains(&want), "{encoding}: {out}");
            rbcop(&dir, &["-A", "--only", cop, "a.rb"]);
            let now = fs::read_to_string(dir.join("a.rb")).unwrap();
            assert_eq!(now, format!("# encoding: {encoding}\n{corrected}"), "{cop}");
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

/// --editor-mode (RuboCop::LSP.enabled?): the Metrics cops report a definition's head, Lint/Syntax
/// has no parser line, and `AutoCorrect: contextual` cops do not correct. The clang output (ranges
/// as carets) was recorded with RuboCop 1.91 in tests/scenarios/editor_mode.
#[test]
fn editor_mode_ranges_and_contextual_autocorrect() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios/editor_mode/project");
    let out = rbcop(&project, &["--editor-mode", "-f", "c", "metrics.rb", "a.rb"]);
    let want = fs::read_to_string(project.join("../clang.txt")).unwrap();
    assert_eq!(text(&out.stdout), want);
    assert_eq!(out.status.code(), Some(1));

    let dir = scratch("editor-mode");
    let src = "# frozen_string_literal: true\n\ndef foo(unused)\n  1\nend\nfoo(1)  \nputs 1\n\n\n";
    fs::write(dir.join("a.rb"), src).unwrap();
    let out = rbcop(&dir, &["--editor-mode", "-f", "s", "-a", "a.rb"]);
    assert!(text(&out.stdout).ends_with("1 file inspected, 3 offenses detected, 2 offenses corrected\n"));
    assert_eq!(out.status.code(), Some(1));
    assert!(fs::read_to_string(dir.join("a.rb")).unwrap().contains("def foo(unused)"));
    let _ = fs::remove_dir_all(&dir);
}

/// Config load errors: the first stderr line as RuboCop 1.91 prints it (Ruby's backtrace, which
/// RuboCop prints after it for most of these, is not reproduced), exit 2.
#[test]
fn config_load_errors_worded_like_rubocop() {
    let cases: &[(&str, &str)] = &[
        ("- a\n- b\n", "Error: Malformed configuration in {D}/.rubocop.yml"),
        ("inherit_from: nope.yml\n", "Configuration file not found: {D}/nope.yml"),
        (
            "Style/StringLiterals: [\n",
            "({D}/.rubocop.yml): did not find expected node content while parsing a flow node at line 2 column 1",
        ),
        ("\"x", "({D}/.rubocop.yml): found unexpected end of stream while scanning a quoted scalar at line 1 column 1"),
        ("a: b: c\n", "({D}/.rubocop.yml): mapping values are not allowed in this context at line 1 column 5"),
        (
            "Foo:\n  Bar: 1\n Baz: 2\n",
            "({D}/.rubocop.yml): did not find expected key while parsing a block mapping at line 1 column 1",
        ),
        (
            "a:\n\t- b\n",
            "({D}/.rubocop.yml): found character that cannot start any token while scanning for the next token at line 2 column 1",
        ),
        (
            "a: &\n",
            "({D}/.rubocop.yml): did not find expected alphabetic or numeric character while scanning an anchor at line 1 column 4",
        ),
        // libyaml: every `:` in a flow collection is a value indicator (#527), and a simple key
        // is limited to one line there too (#528).
        (
            "Layout/LineLength:\n  AllowedPatterns: [:foo, :bar]\n",
            "({D}/.rubocop.yml): did not find expected node content while parsing a flow node at line 2 column 21",
        ),
        (
            "Layout/LineLength:\n  X: {foo\n    : bar}\n",
            "({D}/.rubocop.yml): did not find expected ',' or '}' while parsing a flow mapping at line 2 column 6",
        ),
        (
            "a:\n  - b\n\t\n",
            "({D}/.rubocop.yml): found a tab character that violates indentation while scanning a plain scalar at line 2 column 5",
        ),
        // `|`/`>` start no token in a flow collection (#539); `x:` before a flow indicator (#540).
        (
            "Metrics/BlockLength:\n  AllowedMethods: [>a, b]\n",
            "({D}/.rubocop.yml): found character that cannot start any token while scanning for the next token at line 2 column 20",
        ),
        (
            "Metrics/BlockLength: {AllowedMethods:[a]}\n",
            "({D}/.rubocop.yml): found unexpected ':' while scanning a plain scalar at line 1 column 23",
        ),
        // libyaml's problem and mark (#541): no context mark is line 1 column 1; the parser, not
        // the scanner, rejects content after a quoted scalar; anchor names; directives.
        ("  a: 1\nb: 2\n", "({D}/.rubocop.yml): did not find expected <document start> at line 1 column 1"),
        (
            "a: ['b' 'c']\n",
            "({D}/.rubocop.yml): did not find expected ',' or ']' while parsing a flow sequence at line 1 column 4",
        ),
        (
            "a: &b'x'\n",
            "({D}/.rubocop.yml): did not find expected alphabetic or numeric character while scanning an anchor at line 1 column 4",
        ),
        (
            "%Foo\n---\na: 1\n",
            "({D}/.rubocop.yml): found unknown directive name while scanning a directive at line 1 column 1",
        ),
        // YAMLDuplicationChecker reads `value` of each mapping key node during the parse; the
        // unknown alias is ToRuby's, after a syntax error.
        ("a:\n  ? [x]\n  : 1\n", "undefined method 'value' for an instance of Psych::Nodes::Sequence"),
        (
            "a: *zz\nb: [\n",
            "({D}/.rubocop.yml): did not find expected node content while parsing a flow node at line 3 column 1",
        ),
        ("a: *x\n", "An alias referenced an unknown anchor: x"),
        ("b: 2020-01-01\n", "Tried to load unspecified class: Date"),
        ("b: 2020-01-01 10:00:00\n", "Tried to load unspecified class: Time"),
        ("a: !ruby/object:Foo {}\n", "Tried to load unspecified class: Foo"),
        // A list set to `~` is removed by the merge: Naming/PredicatePrefix#validate_config reads nil.
        (
            "AllCops:\n  NewCops: disable\nNaming/PredicatePrefix:\n  NamePrefix: ~\n",
            "undefined method 'include?' for nil",
        ),
        (
            "AllCops:\n  NewCops: disable\nNaming/PredicatePrefix:\n  ForbiddenPrefixes: ~\n",
            "undefined method 'each' for nil",
        ),
        (
            "AllCops:\n  NewCops: disable\nNaming/PredicatePrefix:\n  NamePrefix: 1\n",
            "undefined method 'include?' for an instance of Integer",
        ),
        // libyaml 0.2.5 and Psych's ToRuby (#560, #561, #565, #566, #571, #574, #580): a BOM counts a
        // column, control characters, NEL/LS breaks, `:` before a flow indicator, tags, streams
        // after `...`, directives, block scalar indentation.
        (
            "\u{FEFF}AllCops:\n  SuggestExtensions: false\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): did not find expected <document start> at line 1 column 1",
        ),
        (
            "Layout/LineLength:\n  X: [a :]\n",
            "({D}/.rubocop.yml): found unexpected ':' while scanning a plain scalar at line 2 column 7",
        ),
        (
            "Layout/LineLength:\n  X: [a :, b]\n",
            "({D}/.rubocop.yml): found unexpected ':' while scanning a plain scalar at line 2 column 7",
        ),
        (
            "Layout/LineLength:\n  X: {a :}\n",
            "({D}/.rubocop.yml): found unexpected ':' while scanning a plain scalar at line 2 column 7",
        ),
        (
            "Layout/LineLength:\n  X: [a :{b}]\n",
            "({D}/.rubocop.yml): found unexpected ':' while scanning a plain scalar at line 2 column 7",
        ),
        (
            "Layout/LineLength:\n  X: [a b :]\n",
            "({D}/.rubocop.yml): found unexpected ':' while scanning a plain scalar at line 2 column 7",
        ),
        (
            "Layout/LineLength:\n  X: [? : b]\n",
            "({D}/.rubocop.yml): did not find expected ',' or ']' while parsing a flow sequence at line 2 column 6",
        ),
        (
            "AllCops:\n  NewCops: enable\n...\nStyle/Foo: 1\n",
            "({D}/.rubocop.yml): did not find expected <document start> at line 1 column 1",
        ),
        (
            "...\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): did not find expected node content while parsing a block node at line 1 column 1",
        ),
        (
            "%TAG ! a\n%TAG ! b\n---\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): found duplicate %TAG directive at line 1 column 1",
        ),
        (
            "AllCops:\n  NewCops: enable\n# \x07\n",
            "({D}/.rubocop.yml): control characters are not allowed at line 1 column 1",
        ),
        (
            "Layout/LineLength:\n  X: b\u{007F}\n",
            "({D}/.rubocop.yml): control characters are not allowed at line 1 column 1",
        ),
        (
            "Layout/LineLength:\n  X: \u{FFFE}\n",
            "({D}/.rubocop.yml): control characters are not allowed at line 1 column 1",
        ),
        (
            "Layout/LineLength:\n  X: x\u{2028}y\n",
            "({D}/.rubocop.yml): could not find expected ':' while scanning a simple key at line 3 column 1",
        ),
        (
            "Layout/LineLength:\n  X: x\u{0085}y\n",
            "({D}/.rubocop.yml): could not find expected ':' while scanning a simple key at line 3 column 1",
        ),
        (
            "Layout/LineLength:\n  X: [!b]\n",
            "({D}/.rubocop.yml): did not find expected whitespace or line break while scanning a tag at line 2 column 7",
        ),
        (
            "Layout/LineLength:\n  X: {!b}\n",
            "({D}/.rubocop.yml): did not find expected whitespace or line break while scanning a tag at line 2 column 7",
        ),
        (
            "Layout/LineLength:\n  X: !!str#c\n",
            "({D}/.rubocop.yml): did not find expected whitespace or line break while scanning a tag at line 2 column 6",
        ),
        ("Layout/LineLength:\n  X: !!timestamp 2001-01-01\n", "Tried to load unspecified class: Date"),
        ("Layout/LineLength:\n  X: !!set {a: ~}\n", "Tried to load unspecified class: Psych::Set"),
        ("Layout/LineLength:\n  X: !ruby/range 1..2\n", "Tried to load unspecified class: Range"),
        ("Layout/LineLength:\n  X: !ruby/class String\n", "Tried to load unspecified class: String"),
        ("Layout/LineLength:\n  X: !!float x\n", "invalid value for Float(): \"x\""),
        (
            "%YAML 1\n---\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): did not find expected digit or '.' character while scanning a %YAML directive at line 1 column 1",
        ),
        (
            "%YAML\n---\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): did not find expected version number while scanning a %YAML directive at line 1 column 1",
        ),
        (
            "%YAML 1.123456789012\n---\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): found extremely long version number while scanning a %YAML directive at line 1 column 1",
        ),
        (
            "%TAG ! \n---\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): did not find expected tag URI while parsing a %TAG directive at line 1 column 1",
        ),
        (
            "%TAG !\n---\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): did not find expected whitespace while scanning a %TAG directive at line 1 column 1",
        ),
        (
            "%TAG x y\n---\nLayout/LineLength:\n  Max: 9\n",
            "({D}/.rubocop.yml): did not find expected '!' while scanning a tag directive at line 1 column 1",
        ),
        (
            "Layout/LineLength:\n  X: |\n      \n    a\n",
            "({D}/.rubocop.yml): did not find expected key while parsing a block mapping at line 2 column 3",
        ),
        // #569, #570: a directive after an unmarked document needs a `---`; content left of a
        // block scalar's indentation indicator ends the (empty) scalar.
        ("a:\n  b: 1\n%YAML 1.1\n", "({D}/.rubocop.yml): did not find expected <document start> at line 1 column 1"),
        (
            "a: >2-\n false\nb: 1\n",
            "({D}/.rubocop.yml): did not find expected key while parsing a block mapping at line 1 column 1",
        ),
        (
            "AllCops:\n  SuggestExtensions: >2-\n   false\n",
            "({D}/.rubocop.yml): did not find expected key while parsing a block mapping at line 2 column 3",
        ),
    ];
    let dir = scratch("config-errors");
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    for (config, want) in cases {
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        let out = rbcop(&dir, &["-f", "s", "a.rb"]);
        let stderr = text(&out.stderr);
        assert_eq!(
            stderr.lines().next(),
            Some(want.replace("{D}", &rbcop::config::ruby_path(&dir)).as_str()),
            "{config:?}"
        );
        assert_eq!(out.status.code(), Some(2), "{config:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// libyaml checks no indentation inside a flow collection or on a quoted scalar's lines (#516):
/// Psych loads each of these, yaml-rust2 0.13.0 called them "invalid indentation".
#[test]
fn flow_collections_ignore_indentation_like_libyaml() {
    let cases: &[(&str, &str)] = &[
        ("Metrics/BlockLength:\n  AllowedMethods: [\n    \"foo\",\n  ]\n", "\n  - foo\n"),
        ("Metrics/BlockLength:\n  AllowedMethods: [\n    'foo',\n ]\n", "\n  - foo\n"),
        ("Metrics/BlockLength:\n  AllowedMethods: [foo,\n  bar]\n", "\n  - foo\n  - bar\n"),
        ("Metrics/BlockLength:\n  AllowedMethods: [\n\"foo\",\nbar]\n", "\n  - foo\n  - bar\n"),
        ("Metrics/BlockLength:\n  AllowedMethods: [\"foo\n  bar\"]\n", "\n  - foo bar\n"),
        ("Metrics/BlockLength:\n  AllowedMethods: \"foo\nbar\"\n", " foo bar\n"),
        // A tab is whitespace in a flow collection and on a quoted scalar's lines (#526).
        ("Metrics/BlockLength:\n  AllowedMethods: [foo,\n\tbar]\n", "\n  - foo\n  - bar\n"),
        ("Metrics/BlockLength:\n  AllowedMethods:\n  - \"foo\n\tbar\"\n", "\n  - foo bar\n"),
        ("Metrics/BlockLength:\n  AllowedMethods: ['foo\n  \tbar', \"a\\\n\tb\"]\n", "\n  - foo bar\n  - ab\n"),
        ("Metrics/BlockLength:\n  AllowedMethods:\t[foo]\n", "\n  - foo\n"),
    ];
    let dir = scratch("flow-indent");
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    for (config, want) in cases {
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        let out = rbcop(&dir, &["--show-cops", "Metrics/BlockLength"]);
        assert_eq!(out.status.code(), Some(0), "{config:?}: {}", text(&out.stderr));
        assert!(text(&out.stdout).contains(&format!("  AllowedMethods:{want}")), "{config:?}: {}", text(&out.stdout));
    }
    let _ = fs::remove_dir_all(&dir);
}

/// `--show-cops` values as RuboCop 1.91 loads and dumps them (Psych 5.3.1, libyaml 0.2.5): flow
/// pairs, block scalar headers, tags, merge keys, and the emitter's styles (#561-#564, #566, #567,
/// #571, #572). Each case's text is what follows Layout/LineLength's last default.
#[test]
fn yaml_values_load_and_dump_like_psych() {
    let cases: &[(&str, &str)] = &[
        ("Layout/LineLength:\n  X: [\"a\" :]\n", "  X:\n  - a:\n"),
        ("Layout/LineLength:\n  X: [a :b]\n", "  X:\n  - a :b\n"),
        ("Layout/LineLength:\n  X: [a : b]\n", "  X:\n  - a: b\n"),
        ("Layout/LineLength:\n  X: [a: [b]]\n", "  X:\n  - a:\n    - b\n"),
        ("Layout/LineLength:\n  X: [a: {b: c}]\n", "  X:\n  - a:\n      b: c\n"),
        ("Layout/LineLength:\n  X: [a: []]\n", "  X:\n  - a: []\n"),
        ("Layout/LineLength:\n  X: [a: b, c: [d]]\n", "  X:\n  - a: b\n  - c:\n    - d\n"),
        ("Layout/LineLength:\n  X: [a: !!seq [b]]\n", "  X:\n  - a:\n    - b\n"),
        ("Layout/LineLength:\n  X: [a:\n    [b]]\n", "  X:\n  - a:\n    - b\n"),
        ("Layout/LineLength:\n  X: [? a : [b]]\n", "  X:\n  - a:\n    - b\n"),
        ("Layout/LineLength:\n  X: |#c\n    a\n", "  X: 'a\n  \n    '\n"),
        ("Layout/LineLength:\n  X: >-#c\n    a\n", "  X: a\n"),
        ("Layout/LineLength:\n  X: |\n", "  X: ''\n"),
        ("Layout/LineLength:\n  X: >\n", "  X: ''\n"),
        ("Layout/LineLength:\n  X: |+\n", "  X: ''\n"),
        ("Layout/LineLength:\n  X: |\n\n", "  X: ''\n"),
        ("Layout/LineLength:\n  X: |-\n", "  X: ''\n"),
        ("Layout/LineLength:\n  X: |", "  X: ''\n"),
        ("Layout/LineLength:\n  X: \"a\\n\"\n", "  X: 'a\n  \n    '\n"),
        ("Layout/LineLength:\n  X: \"a\\nb\\n\\n\"\n", "  X: |+\n    a\n    b\n  \n  ...\n"),
        ("Layout/LineLength:\n  X: \"\\U0001F600 \\L\"\n", "  X: \"\\U0001F600 \\L\"\n"),
        ("Layout/LineLength:\n  X: \"\\N\"\n", "  X: \"\\N\"\n"),
        ("Layout/LineLength:\n  X: \"\\ufeff\"\n", "  X: \"\\uFEFF\"\n"),
        ("Layout/LineLength:\n  X: a\u{FEFF}b\n", "  X: \"a\\uFEFFb\"\n"),
        ("Layout/LineLength:\n  X: \"a\\n\\n\"\n", "  X: \"a\\n\\n\"\n"),
        (
            "Layout/LineLength:\n  X: {kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk: 1}\n",
            "  X:\n    ? kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk\n    : 1\n",
        ),
        ("Layout/LineLength:\n  X: [!b,c]\n", "  X:\n  -\n  - c\n"),
        ("Layout/LineLength:\n  <<: [1]\n", "  !!str '<<':\n  - 1\n"),
        ("Layout/LineLength:\n  <<: [{Max: 7}, 1]\n", "  !!str '<<':\n  - Max: 7\n  - 1\n"),
        ("Layout/LineLength:\n  !!str <<: {Max: 7}\n", "  !!str '<<':\n    Max: 7\n"),
        ("Layout/LineLength:\n  <<: 1\n", "  !!str '<<': 1\n"),
        ("Layout/LineLength:\n  X: !ruby/sym a\n", "  X: :a\n"),
        ("Layout/LineLength:\n  X: !!binary aGVsbG8=\n", "  X: hello\n"),
        ("Layout/LineLength:\n  X: !!float \"1\"\n", "  X: 1.0\n"),
        ("Layout/LineLength:\n  X: !!int \"0x10\"\n", "  X: 16\n"),
        ("Layout/LineLength:\n  X: !!bool \"yes\"\n", "  X: true\n"),
        ("Layout/LineLength:\n  X: !!null \"\"\n", "  X:\n"),
        ("Layout/LineLength:\n  X: [a]#c\n", "  X:\n  - a\n"),
        ("Layout/LineLength:\n  X: {a: b}#c\n", "  X:\n    a: b\n"),
        ("Layout/LineLength:\n  X: [a,#c\n    b]\n", "  X:\n  - a\n  - b\n"),
        ("Layout/LineLength:\n  X: !ruby/regexp /a\\/b/i\n", "  X: !ruby/regexp /a\\/b/i\n"),
        ("Layout/LineLength:\n  X: :\"a b\"\n", "  X: :a b\n"),
        ("Layout/LineLength:\n  X: !ruby/sym ''\n", "  X: !ruby/symbol\n"),
    ];
    let dir = scratch("yaml-values");
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    for (config, want) in cases {
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        let out = rbcop(&dir, &["--show-cops", "Layout/LineLength"]);
        assert_eq!(out.status.code(), Some(0), "{config:?}: {}", text(&out.stderr));
        let stdout = text(&out.stdout);
        let tail = stdout.split_once("  SplitStrings: false\n").map(|(_, t)| t.trim_end_matches('\n'));
        assert_eq!(tail, Some(want.trim_end_matches('\n')), "{config:?}");
    }
    // A BOM at the start of the stream (or of a line) is skipped (#560); `...` ends the document.
    for config in [
        "\u{FEFF}# c\nAllCops:\n  SuggestExtensions: false\nLayout/LineLength:\n  Max: 9\n",
        "\u{FEFF}\nLayout/LineLength:\n  Max: 9\n",
        "\u{FEFF}Layout/LineLength:\n  Max: 9\n",
        "Layout/LineLength:\n  Max: 9\n... # c\n",
        "%YAML 1.1#c\n---\nLayout/LineLength:\n  Max: 9\n",
        "Layout/LineLength:\n  Max: 9\n%YAML 1.1\n---\nb: 1\n",
        "Layout/LineLength:\n  Max: 9\n%TAG ! x\n---\nb: 1\n",
    ] {
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        let out = rbcop(&dir, &["--show-cops", "Layout/LineLength"]);
        assert_eq!(out.status.code(), Some(0), "{config:?}: {}", text(&out.stderr));
        assert!(text(&out.stdout).contains("\n  Max: 9\n"), "{config:?}");
        assert!(!text(&out.stderr).contains("namespace"), "{config:?}: {}", text(&out.stderr));
    }
    let _ = fs::remove_dir_all(&dir);
}

/// An AmbiguousCopName abort inside rubocop-rspec's TopLevelGroup cops (on_new_investigation in
/// RuboCop) is a cop error without a location (#511); other RSpec cops keep the node's.
#[test]
fn top_level_group_cop_errors_have_no_location() {
    let dir = scratch("top-level-group");
    fs::write(
        dir.join(".rubocop.yml"),
        "plugins:\n  - rubocop-rspec\nAllCops:\n  NewCops: disable\n  SuggestExtensions: false\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("spec")).unwrap();
    let spec = "# rubocop:disable SelfAssignment\ndescribe \"foo\" do\n  it { expect(1).to eq 1 }\nend\ndescribe Bar do\nend\n";
    fs::write(dir.join("spec/e_spec.rb"), spec).unwrap();
    let out = rbcop(&dir, &["spec/e_spec.rb"]);
    let file = rbcop::config::ruby_path(&dir.join("spec/e_spec.rb"));
    let errors: Vec<String> = text(&out.stderr)
        .lines()
        .filter_map(|l| l.strip_prefix("An error occurred while "))
        .map(|l| l.replace(&file, "F"))
        .collect();
    for want in ["RSpec/DescribeClass cop was inspecting F.", "RSpec/MultipleDescribes cop was inspecting F."] {
        assert!(errors.iter().any(|e| e == want), "{errors:?}");
    }
    assert!(errors.iter().any(|e| e == "RSpec/EmptyExampleGroup cop was inspecting F:5:0."), "{errors:?}");
    let _ = fs::remove_dir_all(&dir);
}

/// `require:` registers a local cop file at its place, between gems too (#579): a gem with a
/// config before it memoizes the unqualified cop names first (no `no department given` warning
/// for a name only the later cops share), and the AmbiguousCopName candidates come in
/// registration order. Style/DirectiveScope's cop error there has no location (#578).
#[test]
fn local_require_between_gems_registers_in_place() {
    let dir = scratch("local-require-between-gems");
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::write(
        dir.join("lib/my_cop.rb"),
        "module RuboCop\n  module Cop\n    module Custom\n      class Casecmp < Base\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(
        dir.join(".rubocop.yml"),
        "require: [rubocop-rspec, ./lib/my_cop.rb, rubocop-performance]\nAllCops:\n  NewCops: enable\n  SuggestExtensions: false\n",
    )
    .unwrap();
    fs::write(
        dir.join("a.rb"),
        "# frozen_string_literal: true\n\n# rubocop:disable Casecmp\na = \"a\".downcase == \"b\"\n# rubocop:enable Casecmp\n",
    )
    .unwrap();
    let out = rbcop(&dir, &["-f", "e", "a.rb"]);
    let stderr = text(&out.stderr).replace(&format!("{}/", rbcop::config::ruby_path(&dir)), "");
    assert_eq!(out.status.code(), Some(2));
    assert!(!stderr.contains("no department given"), "{stderr}");
    assert!(stderr.contains("An error occurred while Style/DirectiveScope cop was inspecting a.rb.\n"), "{stderr}");
    assert!(
        stderr.ends_with(
            "Error: Ambiguous cop name `Casecmp` used in a.rb needs department qualifier. Did you mean Custom/Casecmp \
             or Performance/Casecmp?\n"
        ),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Migration/DepartmentName qualifies a bare name by the legacy cop names of RuboCop and of the
/// loaded plugins (rubocop-rspec's obsoletion rules, #583).
#[test]
fn department_name_uses_plugin_legacy_names() {
    let dir = scratch("department-name-legacy");
    fs::write(
        dir.join(".rubocop.yml"),
        "plugins: [rubocop-rspec]\nAllCops:\n  NewCops: disable\n  SuggestExtensions: false\n",
    )
    .unwrap();
    for (name, fixed) in [("FactoryBot", "RSpec/FactoryBot/*"), ("Capybara", "RSpec/Capybara/FeatureMethods")] {
        let file = dir.join("a.rb");
        fs::write(&file, format!("x = 1 # rubocop:disable Layout/ClassStructure, {name}\np x\n")).unwrap();
        let out = rbcop(&dir, &["-f", "e", "--only", "Migration/DepartmentName", "a.rb"]);
        assert!(
            text(&out.stdout).contains(":1:48: C: [Correctable] Migration/DepartmentName: Department name is missing."),
            "{}",
            text(&out.stdout)
        );
        rbcop(&dir, &["-A", "--only", "Migration/DepartmentName", "a.rb"]);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            format!("x = 1 # rubocop:disable Layout/ClassStructure, {fixed}\np x\n")
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

/// An enable directive opts a cop in past its target Ruby range too (Team#roundup_relevant_cops,
/// #538): Security/YAMLLoad (maximum 3.0) runs at 3.3 in a file that enables it, and a
/// disable/enable pair around its offense is not redundant.
#[test]
fn enable_directive_opts_in_outside_target_ruby() {
    let dir = scratch("enable-target-ruby");
    fs::write(
        dir.join(".rubocop.yml"),
        "AllCops:\n  TargetRubyVersion: 3.3\n  SuggestExtensions: false\n  NewCops: enable\n",
    )
    .unwrap();
    fs::write(
        dir.join("c.rb"),
        "# frozen_string_literal: true\n\n# rubocop:enable Security/YAMLLoad\np YAML.load(x)\n",
    )
    .unwrap();
    fs::write(
        dir.join("d.rb"),
        "# frozen_string_literal: true\n\nbegin\n  # rubocop:disable Security/YAMLLoad\n  p YAML.load(x)\n  \
         # rubocop:enable Security/YAMLLoad\nrescue StandardError\n  nil\nend\n",
    )
    .unwrap();
    let out = rbcop(&dir, &["-f", "e", "c.rb", "d.rb"]);
    let d = rbcop::config::ruby_path(&dir);
    assert_eq!(
        text(&out.stdout).replace(&d, "D"),
        "D/c.rb:3:18: W: [Correctable] Lint/RedundantCopEnableDirective: Unnecessary enabling of Security/YAMLLoad.\n\
         D/c.rb:4:8: W: [Correctable] Security/YAMLLoad: Prefer using `YAML.safe_load` over `YAML.load`.\n"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A `RSpec: Language` list set to `~` is nil to rubocop-rspec's Language helpers, which read it
/// bare: each cop that asks it raises (#529).
#[test]
fn rspec_language_list_set_to_nil_raises() {
    let dir = scratch("rspec-language-nil");
    let config = "plugins:\n  - rubocop-rspec\nAllCops:\n  NewCops: enable\n  SuggestExtensions: false\n\
                  RSpec:\n  Language:\n    Includes:\n      Examples: ~\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    fs::create_dir_all(dir.join("spec")).unwrap();
    fs::write(
        dir.join("spec/foo_spec.rb"),
        "# frozen_string_literal: true\n\ndescribe Foo do\n  it_behaves_like \"x\"\nend\n",
    )
    .unwrap();
    let out = rbcop(&dir, &["--only", "RSpec", "spec/foo_spec.rb"]);
    let file = rbcop::config::ruby_path(&dir.join("spec/foo_spec.rb"));
    let printed: Vec<String> = text(&out.stderr)
        .lines()
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.strip_prefix("An error occurred while "))
        .map(|l| l.replace(&file, "F"))
        .collect();
    assert_eq!(
        printed,
        [
            "RSpec/EmptyExampleGroup cop was inspecting F:3:0.",
            "RSpec/SharedExamples cop was inspecting F:3:0.",
            "RSpec/SharedExamples cop was inspecting F:4:2."
        ]
    );
    assert!(text(&out.stdout).contains("no offenses detected"), "{}", text(&out.stdout));
    let _ = fs::remove_dir_all(&dir);
}

/// The nil list is asked where RuboCop asks it (#575, #576, #577): ancestors nearest first, the
/// arity before the list, each on_block and on_send raising on its own, and the offenses found
/// before a raise kept.
#[test]
fn rspec_language_nil_list_asked_in_rubocop_order() {
    let dir = scratch("rspec-language-nil-order");
    fs::create_dir_all(dir.join("spec")).unwrap();
    let file = rbcop::config::ruby_path(&dir.join("spec/foo_spec.rb"));
    type Case<'a> = (&'a str, &'a str, &'a str, &'a [&'a str], &'a [&'a str]);
    let cases: [Case; 21] = [
        (
            "Examples:\n      Focused: ~",
            "RSpec/VoidExpect",
            "describe Foo do\n  it { expect(1) }\nend\n",
            &[
                "F:4:8: C: RSpec/VoidExpect: Do not use `expect()` without `.to` or `.not_to`. Chain the methods or remove it.",
            ],
            &[],
        ),
        (
            "Hooks: ~",
            "RSpec/HookArgument",
            "RSpec.describe Foo do\n  it \"a\", :focus do\n    expect(1).to eq 1\n  end\nend\n",
            &[],
            &["F:3:0."],
        ),
        (
            "Examples:\n      Regular: ~",
            "RSpec/VoidExpect",
            "RSpec.describe Foo do\n  it \"a\" do\n    expect { a }\n  end\nend\n",
            &[],
            &["F:5:4.", "F:5:4."],
        ),
        (
            "Examples:\n      Regular: ~",
            "RSpec/LeakyLocalVariable",
            "x = 1\nRSpec.describe Foo do\n  before { x }\n  it { expect(x) }\nend\n",
            &[
                "F:3:1: C: RSpec/LeakyLocalVariable: Do not use local variables defined outside of examples inside of them.",
            ],
            &["F."],
        ),
        (
            "ExampleGroups:\n      Skipped: ~",
            "RSpec/RepeatedSubjectCall",
            "RSpec.describe Foo do\n  it \"a\" do\n    expect(1).to eq 1\n  end\nend\n",
            &[],
            &[],
        ),
        // the example scope is looked up before the variable name (#601)
        (
            "ExampleGroups: ~",
            "RSpec/ExpectOutput",
            "describe Foo do\n  before do\n    $a = 1\n  end\nend\n",
            &[],
            &["F:5:4."],
        ),
        // a single-statement group body's child nodes: an assignment's value, a def's body (#602)
        (
            "Helpers: ~",
            "RSpec/ScatteredLet",
            "describe Foo do\n  context \"x\" do\n    x = foo(1, 2)\n  end\nend\n",
            &[],
            &["F:4:2."],
        ),
        (
            "Helpers: ~",
            "RSpec/IndexedLet",
            "describe Foo do\n  context \"x\" do\n    def matcher(min, max)\n      be_between(min, max)\n    end\n  end\nend\n",
            &[],
            &["F:4:2."],
        ),
        (
            "Helpers: ~",
            "RSpec/OverwritingSetup",
            "describe Foo do\n  it do\n    group = RSpec.describe do\n      ex = example(\"x\") { }\n    end\n  end\nend\n",
            &[],
            &["F:5:12."],
        ),
        // an index op-assign's send gets on_send (#603); an attribute op-assign's receiver is chained (#607)
        (
            "ExampleGroups: ~",
            "RSpec/VariableDefinition",
            "describe Foo do\n  it do\n    @h[k] += 1\n  end\nend\n",
            &[],
            &[],
        ),
        (
            "Examples: ~",
            "RSpec/Focus",
            "describe Foo do\n  it do\n    a.b ||= 1\n  end\nend\n",
            &[],
            &["F:3:0.", "F:4:2."],
        ),
        // a block on `super` is a parser block (#606)
        (
            "Examples: ~",
            "RSpec/EmptyExampleGroup",
            "describe Foo do\n  super do\n    it { }\n  end\nend\n",
            &[],
            &["F:3:0."],
        ),
        (
            "Expectations: ~",
            "RSpec/EmptyExampleGroup",
            "describe Foo do\n  super do\n    it { }\n  end\nend\n",
            &[],
            &[],
        ),
        (
            "ExampleGroups: ~",
            "RSpecRails/AvoidSetupHook",
            "describe Foo do\n  it do\n    super do\n    end\n  end\nend\n",
            &[],
            &["F:3:0.", "F:4:2.", "F:5:4."],
        ),
        // an `if` body's statements are a `begin`, no child of the `if`; a hook pattern checks
        // its arity before the list
        ("Helpers: ~", "RSpec/ScatteredLet", "describe Foo do\n  if c\n    foo(1, 2)\n    bar\n  end\nend\n", &[], &[]),
        (
            "Hooks: ~",
            "RSpec/SortMetadata",
            "RSpec.configure do |c|\n  c.on_example_group_definition do |g|\n    g\n  end\nend\n",
            &[],
            &[],
        ),
        // a group's own send is its first child: let? asks Helpers of a two-argument one; a
        // namespaced casgn is asked inside_describe_block?
        ("Helpers: ~", "RSpec/LetSetup", "describe Foo, :meta do\nend\n", &[], &["F:3:0."]),
        ("ExampleGroups: ~", "RSpec/LeakyConstantDeclaration", "describe Foo do\n  ::A = 1\nend\n", &[], &["F:4:2."]),
        // a subject that is no sibling (`subject { } if c`) never stops LeadingSubject's walk: the
        // later example is asked hook? (#622)
        (
            "Hooks: ~",
            "RSpec/LeadingSubject",
            "describe Foo do\n  subject(:x) { 2 } if c\n  it { }\nend\n",
            &[],
            &["F:4:2."],
        ),
        // a group body that is one `super { }` / `super(1) { }`: its child nodes are the block's
        // args and body (#623)
        (
            "Helpers: ~",
            "RSpec/EmptyLineAfterFinalLet",
            "describe Foo do\n  context \"a\" do\n    super { it { } }\n  end\nend\n",
            &[],
            &["F:4:2."],
        ),
        (
            "Subjects: ~",
            "RSpec/OverwritingSetup",
            "describe Foo do\n  context \"b\" do\n    super(1) { it { } }\n  end\nend\n",
            &[],
            &["F:4:2."],
        ),
    ];
    for (list, cop, source, offenses, errors) in cases {
        let config = format!(
            "plugins:\n  - rubocop-rspec\n  - rubocop-rspec_rails\nAllCops:\n  NewCops: enable\n  SuggestExtensions: false\nRSpec:\n  Language:\n    {list}\n"
        );
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        fs::write(dir.join("spec/foo_spec.rb"), format!("# frozen_string_literal: true\n\n{source}")).unwrap();
        let out = rbcop(&dir, &["-f", "e", "--only", cop, "spec/foo_spec.rb"]);
        let stdout = text(&out.stdout).replace(&file, "F");
        assert_eq!(stdout.lines().collect::<Vec<_>>(), offenses, "{cop} {list}");
        let printed: Vec<String> = text(&out.stderr)
            .lines()
            .take_while(|l| !l.is_empty())
            .filter_map(|l| {
                l.strip_prefix(&format!("An error occurred while {cop} cop was inspecting "))
                    .map(|l| l.replace(&file, "F"))
            })
            .collect();
        assert_eq!(printed, errors, "{cop} {list}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A numeric setting given as a String or Symbol raises where the cop compares it (#610): the
/// error at the node (a block's at its send), or at the file for an investigation hook.
#[test]
fn string_numeric_setting_raises_where_compared() {
    let dir = scratch("string-numeric");
    let file = rbcop::config::ruby_path(&dir.join("a.rb"));
    let cases: [(&str, &str, &[&str]); 3] = [
        ("Layout/LineLength:\n  Max: \"80\"", "x = 1\nfoo(1, 2)\n", &["F:2:0.", "F."]),
        ("Naming/BlockParameterName:\n  MinNameLength: \"2\"", "foo do |a|\nend\n", &["F:1:0."]),
        ("Metrics/MethodLength:\n  Max: :\"2\"", "def a\n  1\nend\n", &["F:1:0."]),
    ];
    for (cfg, source, errors) in cases {
        let config = format!("AllCops:\n  NewCops: enable\n  SuggestExtensions: false\n{cfg}\n");
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        fs::write(dir.join("a.rb"), source).unwrap();
        let cop = cfg.split(':').next().unwrap();
        let out = rbcop(&dir, &["-f", "e", "--only", cop, "a.rb"]);
        assert_eq!(text(&out.stdout), "", "{cfg}");
        let printed: Vec<String> = text(&out.stderr)
            .lines()
            .take_while(|l| !l.is_empty())
            .filter_map(|l| {
                l.strip_prefix(&format!("An error occurred while {cop} cop was inspecting "))
                    .map(|l| l.replace(&file, "F"))
            })
            .collect();
        assert_eq!(printed, errors, "{cfg}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Numeric settings are read where and as each cop's Ruby source reads them (#620, #621): a bare
/// compare keeps a Float (compared, printed as Ruby prints it), `Integer()` takes a numeric
/// String and raises on a Symbol, IndexedLet only reads `Max` for a group of indexed lets.
#[test]
fn numeric_settings_read_per_cop() {
    let dir = scratch("numeric-per-cop");
    fs::create_dir_all(dir.join("spec")).unwrap();
    fs::create_dir_all(dir.join("test")).unwrap();
    let test = rbcop::config::ruby_path(&dir.join("test/a_test.rb"));
    let file = rbcop::config::ruby_path(&dir.join("a.rb"));
    let spec = rbcop::config::ruby_path(&dir.join("spec/a_spec.rb"));
    let nesting = "def a\n  if x\n    if y\n      1\n    end\n  end\nend\ndef b; end\n";
    let minitest =
        "class FooTest < Minitest::Test\n  def test_a\n    assert a\n    assert b\n    assert c\n  end\nend\n";
    let example =
        "describe Foo do\n  let(:a) { 1 }\n  it do\n    expect(a).to eq(1)\n    expect(a).to eq(2)\n  end\nend\n";
    // (config, path, source, offenses, error locations)
    type NumCase<'a> = (&'a str, &'a str, &'a str, &'a [&'a str], &'a [&'a str]);
    let cases: &[NumCase] = &[
        (
            "Metrics/BlockNesting:\n  Max: 1.5",
            "a.rb",
            nesting,
            &["F:3:5: R: Metrics/BlockNesting: Avoid more than 1.5 levels of block nesting."],
            &[],
        ),
        (
            "Layout/EmptyLineBetweenDefs:\n  NumberOfEmptyLines: 1.5",
            "a.rb",
            nesting,
            &[
                "F:8:1: C: [Correctable] Layout/EmptyLineBetweenDefs: Expected 1.5 empty lines between method definitions; found 0.",
            ],
            &[],
        ),
        ("Layout/LineLength:\n  Max: 5.5", "a.rb", nesting, &[], &["F."]),
        (
            "Minitest/MultipleAssertions:\n  Max: \"2\"",
            "test/a_test.rb",
            minitest,
            &["T:2:3: C: Minitest/MultipleAssertions: Test case has too many assertions [3/2]."],
            &[],
        ),
        ("RSpec/IndexedLet:\n  Max: \"3\"", "spec/a_spec.rb", example, &[], &[]),
        ("RSpec/MultipleExpectations:\n  Max: :a", "spec/a_spec.rb", example, &[], &["S:3:2."]),
        ("RSpec/NestedGroups:\n  Max: :a", "spec/a_spec.rb", example, &[], &["S."]),
    ];
    for (cfg, path, source, offenses, errors) in cases {
        let config = format!(
            "plugins:\n  - rubocop-minitest\n  - rubocop-rspec\nAllCops:\n  NewCops: enable\n  SuggestExtensions: false\n{cfg}\n"
        );
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        fs::write(dir.join(path), source).unwrap();
        let cop = cfg.split(':').next().unwrap();
        let out = rbcop(&dir, &["-f", "e", "--only", cop, path]);
        let stdout = text(&out.stdout).replace(&spec, "S").replace(&test, "T").replace(&file, "F");
        assert_eq!(stdout.lines().collect::<Vec<_>>(), *offenses, "{cfg}");
        let printed: Vec<String> = text(&out.stderr)
            .lines()
            .take_while(|l| !l.is_empty())
            .filter_map(|l| {
                l.strip_prefix(&format!("An error occurred while {cop} cop was inspecting "))
                    .map(|l| l.replace(&spec, "S").replace(&file, "F"))
            })
            .collect();
        assert_eq!(printed, *errors, "{cfg}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// RuboCop's built-in plugin is one for a String `plugins:` entry only: a Hash entry requires its
/// `require_path` (default: the name, no such file) and needs a plugin class (#597).
#[test]
fn internal_affairs_hash_entry_is_no_builtin() {
    let dir = scratch("internal-affairs-hash");
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nx = 1\np x\n").unwrap();
    let cases = [
        ("{}", 2, "cannot load such file -- rubocop-internal_affairs"),
        (
            "{plugin_class_name: RuboCop::InternalAffairs::Plugin}",
            2,
            "cannot load such file -- rubocop-internal_affairs",
        ),
        (
            "{require_path: rubocop/cop/internal_affairs}",
            2,
            "Error: Failed to load plugin `rubocop-internal_affairs` because the corresponding plugin class could not be \
             determined for instantiation.",
        ),
        ("{enabled: false}", 0, ""),
    ];
    for (entry, status, first) in cases {
        let config = format!(
            "plugins:\n  - rubocop-internal_affairs: {entry}\nAllCops:\n  NewCops: disable\n  SuggestExtensions: false\n"
        );
        fs::write(dir.join(".rubocop.yml"), config).unwrap();
        let out = rbcop(&dir, &["-f", "e", "a.rb"]);
        assert_eq!(out.status.code(), Some(status), "{entry}");
        assert_eq!(text(&out.stderr).lines().next().unwrap_or(""), first, "{entry}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Lint/RedundantCopDisableDirective's did-you-mean list is the registry of the first file that
/// described an unknown cop name (SIMILAR_COP_NAMES_CACHE, #599): a plugin a later subdirectory
/// config loads is not in it.
#[test]
fn similar_cop_names_frozen_at_first_unknown_name() {
    let dir = scratch("similar-cop-names");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  SuggestExtensions: false\n").unwrap();
    fs::write(dir.join("sub/.rubocop.yml"), "plugins: [rubocop-rspec]\n").unwrap();
    fs::write(
        dir.join("sub/a.rb"),
        "# frozen_string_literal: true\n\nx = 1 # rubocop:disable RSpec/Capybara/FeatureMethods\np x\n",
    )
    .unwrap();
    let redundant = |out: &Output| -> Vec<String> {
        text(&out.stdout)
            .lines()
            .filter(|l| l.contains("Redundant"))
            .map(|l| l.split(": W: ").nth(1).unwrap().to_string())
            .collect()
    };
    for (b, last) in [
        ("x = 1 # rubocop:disable Style/Foo\np x\n", "(unknown cop)"),
        ("x = 1\np x\n", "(did you mean `RSpec/DescribeMethod`?)"),
    ] {
        fs::write(dir.join("b.rb"), b).unwrap();
        let out = rbcop(&dir, &["-f", "e"]);
        let lines = redundant(&out);
        assert!(
            lines.last().is_some_and(|l| l.ends_with(&format!("`RSpec/Capybara/FeatureMethods` {last}."))),
            "{lines:?}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

/// RSpec/DiscardedMatcher with a String CustomMatcherMethods (#502): every receiverless send
/// raises, and a plain block's on_block raises again; a numblock call raises once.
#[test]
fn discarded_matcher_string_setting_raises_per_callback() {
    let dir = scratch("discarded-matcher");
    let config = "plugins:\n  - rubocop-rspec\nAllCops:\n  NewCops: disable\n  SuggestExtensions: false\n\
                  RSpec/DiscardedMatcher:\n  CustomMatcherMethods: foo\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    fs::create_dir_all(dir.join("spec")).unwrap();
    fs::write(dir.join("spec/a_spec.rb"), "describe \"x\" do\nend\nbar { _1 }\nx.y { 1 }\n").unwrap();
    let out = rbcop(&dir, &["--only", "RSpec/DiscardedMatcher"]);
    let file = rbcop::config::ruby_path(&dir.join("spec/a_spec.rb"));
    let stderr = text(&out.stderr);
    let printed: Vec<String> = stderr
        .lines()
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.strip_prefix("An error occurred while RSpec/DiscardedMatcher cop was inspecting "))
        .map(|l| l.replace(&file, "F"))
        .collect();
    assert_eq!(printed, ["F:1:0.", "F:1:0.", "F:3:0.", "F:4:0."]);
    let _ = fs::remove_dir_all(&dir);
}

/// DisplayStyleGuide: a StyleGuide anchor resolves against the base URL of its cop's department, also
/// when a cop of another department has the same anchor (RuboCop 1.93.0; it used the first one, #508).
#[test]
fn style_guide_urls_are_resolved_per_department() {
    let dir = scratch("style-guide-cache");
    let config = "plugins: [rubocop-rspec]\nAllCops:\n  SuggestExtensions: false\n  DisabledByDefault: true\n  \
                  DisplayStyleGuide: true\nStyle/ClassCheck:\n  Enabled: true\n  StyleGuide: '#same'\n\
                  RSpec/ClassCheck:\n  Enabled: true\n  StyleGuide: '#same'\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    fs::write(dir.join("a.rb"), "x.kind_of?(Y)\n").unwrap();
    fs::create_dir_all(dir.join("spec")).unwrap();
    fs::write(dir.join("spec/b_spec.rb"), "describe Foo do\n  it { expect(x).to be_a_kind_of(Y) }\nend\n").unwrap();
    for files in [["a.rb", "spec/b_spec.rb"], ["spec/b_spec.rb", "a.rb"]] {
        let out = text(&rbcop(&dir, &["-f", "e", files[0], files[1]]).stdout);
        for (cop, base) in [("Style", "https://rubystyle.guide"), ("RSpec", "https://rspec.rubystyle.guide")] {
            let line = out.lines().find(|l| l.contains(&format!("{cop}/ClassCheck"))).unwrap();
            assert!(line.contains(&format!("({base}#same")), "{out}");
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

/// The error summary lists every raise, two at one location too (#501); under -a/-A only the last
/// (non-correcting) pass runs the cops that do not correct, so their errors are not repeated.
#[test]
fn cop_error_summary_keeps_duplicates() {
    let dir = scratch("error-dups");
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\nLint/Debugger:\n  DebuggerMethods: x\n")
        .unwrap();
    let file = dir.join("a.rb");
    for (args, lines) in [(&[][..], [1, 1, 3]), (&["-a"][..], [1, 1, 3]), (&["-A"][..], [3, 3, 5])] {
        fs::write(&file, "binding.pry\nx = \"a\"\nputs  x\n").unwrap();
        let out = rbcop(&dir, &[args, &["a.rb"]].concat());
        let stderr = text(&out.stderr);
        let summary = stderr.split_once("3 errors occurred:\n").map(|s| s.1).unwrap_or_else(|| panic!("{stderr}"));
        let want: Vec<String> = lines
            .iter()
            .map(|l| {
                format!(
                    "An error occurred while Lint/Debugger cop was inspecting {}:{l}:0.",
                    rbcop::config::ruby_path(&file)
                )
            })
            .collect();
        assert_eq!(summary.lines().take(3).collect::<Vec<_>>(), want, "{args:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Cop errors printed during the run come in target order, whichever worker finishes first (#507).
#[test]
fn cop_errors_print_in_target_order() {
    let dir = scratch("error-order");
    fs::write(
        dir.join(".rubocop.yml"),
        "AllCops:\n  NewCops: disable\n  SuggestExtensions: false\nNaming/FileName:\n  ExpectMatchingDefinition: true\n  AllowedAcronyms: CLI\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("lib")).unwrap();
    let mut want = Vec::new();
    for i in 0..16 {
        let name = format!("lib/f{i:02}.rb");
        // Bigger files first in the worker queue: the last target is the largest.
        let body = format!("# frozen_string_literal: true\n\n{}class Other; end\n", "x = 1\n".repeat(i * 200));
        fs::write(dir.join(&name), body).unwrap();
        want.push(format!(
            "An error occurred while Naming/FileName cop was inspecting {}.",
            rbcop::config::ruby_path(&dir.join(&name))
        ));
    }
    for _ in 0..3 {
        let out = rbcop(&dir, &["--only", "Naming/FileName"]);
        let stderr = text(&out.stderr);
        let printed: Vec<&str> =
            stderr.lines().take_while(|l| !l.is_empty()).filter(|l| l.starts_with("An error")).collect();
        assert_eq!(printed, want);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Lint/UnescapedBracketInRegexp -A on the 1.92.1 spec examples RuboCop 1.91.0 never finishes (#680,
/// docs/known-gaps.md): a double-quoted string gets 1.92.1's `\\]`; a `]` after an escape is no
/// offense. Expected output recorded from RuboCop 1.92.1 (status 0: everything left is corrected).
#[test]
fn unescaped_bracket_in_regexp_corrections_converge() {
    let dir = scratch("unescbracket");
    let cases = [
        ("025.rb", "Regexp.new(\"abc]123\")\n", "Regexp.new(\"abc\\\\]123\")\n"),
        ("031.rb", "Regexp.new(\"a\\\\.b]\")\n", "Regexp.new(\"a\\\\.b]\")\n"),
        ("042.rb", "Regexp.compile(%Q{abc]123})\n", "Regexp.compile(%Q{abc\\\\]123})\n"),
        ("048.rb", "Regexp.compile('a\\\\b]')\n", "Regexp.compile('a\\\\b]')\n"),
    ];
    for (name, source, _) in cases {
        fs::write(dir.join(name), source).unwrap();
    }
    let out = rbcop(&dir, &["-A", "--only", "Lint/UnescapedBracketInRegexp", "--force-default-config", "-f", "e", "."]);
    let report = text(&out.stdout).replace(&format!("{}/", rbcop::config::ruby_path(&dir.canonicalize().unwrap())), "");
    let msg = "Lint/UnescapedBracketInRegexp: Regular expression has `]` without escape.";
    assert_eq!(report, format!("025.rb:1:16: W: [Corrected] {msg}\n042.rb:1:22: W: [Corrected] {msg}\n"));
    for (name, _, want) in cases {
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), want, "{name}");
    }
    assert_eq!(out.status.code(), Some(0));
    let _ = fs::remove_dir_all(&dir);
}

/// Option values RuboCop's cops raise on (#114): MinBodyLength / MinBranchesCount not a positive
/// Integer, SafeNavigationChainLength `Max: 0` (add_offense(nil), also for a csend with a block),
/// a zero IndentationWidth with tabs (ZeroDivisionError). Each is a cop error at the visited node
/// (IndentationStyle's in on_new_investigation, so the bare path) and the offense is lost.
/// Expected lines recorded from RuboCop 1.91, unchanged in 1.92.1.
#[test]
fn config_values_cops_raise_on_are_cop_errors() {
    let cases = [
        (
            "Style/GuardClause:\n  MinBodyLength: 0\nStyle/Next:\n  MinBodyLength: 1.5\nStyle/CaseLikeIf:\n  \
             MinBranchesCount: 0\nStyle/HashLikeCase:\n  MinBranchesCount: -1\nStyle/SafeNavigationChainLength:\n  Max: 0\n",
            "def m\n  if a\n    b\n  end\nend\n[1].each do |x|\n  if x\n    y\n  end\nend\nif x == 1\n  a\nelsif x == 2\n  \
             b\nend\ncase x\nwhen 1 then :a\nwhen 2 then :b\nend\nfoo&.bar\nfoo&.bar { }\n",
            "Style/GuardClause,Style/Next,Style/CaseLikeIf,Style/HashLikeCase,Style/SafeNavigationChainLength",
            &[
                "Style/GuardClause:1:0",
                "Style/Next:6:0",
                "Style/CaseLikeIf:11:0",
                "Style/HashLikeCase:16:0",
                "Style/SafeNavigationChainLength:20:0",
                "Style/SafeNavigationChainLength:21:0",
            ][..],
        ),
        (
            "Layout/IndentationWidth:\n  Width: 0\nLayout/IndentationStyle:\n  EnforcedStyle: tabs\n",
            "def m\n  x\nend\n",
            "Layout/IndentationWidth,Layout/IndentationStyle",
            &["Layout/IndentationStyle", "Layout/IndentationWidth:1:0"][..],
        ),
    ];
    for (config, source, only, want) in cases {
        let dir = scratch("configraise");
        fs::write(
            dir.join(".rubocop.yml"),
            format!("AllCops:\n  NewCops: enable\n  SuggestExtensions: false\n{config}"),
        )
        .unwrap();
        fs::write(dir.join("a.rb"), source).unwrap();
        let out = rbcop(&dir, &["--only", only, "-f", "e", "a.rb"]);
        let abs = rbcop::config::ruby_path(&dir.join("a.rb"));
        let want: Vec<String> = want
            .iter()
            .map(|w| match w.split_once(':') {
                Some((cop, at)) => format!("An error occurred while {cop} cop was inspecting {abs}:{at}."),
                None => format!("An error occurred while {w} cop was inspecting {abs}."),
            })
            .collect();
        let err = text(&out.stderr);
        // The end-of-run summary, as a set: rbcop sorts it (runner::take_errors) where RuboCop
        // keeps raise order, and runs on_file cops after the walk, so the errors printed as they
        // happen put IndentationStyle's (RuboCop: on_new_investigation, first) last.
        let mut want = want;
        want.sort();
        let mut got: Vec<&str> = err
            .lines()
            .skip_while(|l| !l.ends_with("errors occurred:"))
            .skip(1)
            .take_while(|l| l.starts_with("An error"))
            .collect();
        got.sort();
        assert_eq!(got, want, "{err}");
        assert_eq!(text(&out.stdout), "", "{only}");
        assert_eq!(out.status.code(), Some(1));
        let _ = fs::remove_dir_all(&dir);
    }
}

/// The processed file name is the expanded absolute path: a cop Warning's `(from file: ...)`, which
/// ExecuteRunner repeats in its end-of-run `N warnings:` summary, one per raise (two -A iterations here).
#[test]
fn file_name_is_the_absolute_path() {
    let dir = scratch("abspath");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/t.rb"), "x = __FILE__ + 'top'\n").unwrap();
    let only = "Style/StringConcatenation,Style/Copyright";
    let out = rbcop(&dir, &["-A", "--only", only, "--force-default-config", "-f", "e", "sub/../sub/t.rb"]);
    let abs = rbcop::config::ruby_path(&dir.join("sub/t.rb"));
    // 1.92: Style/StringConcatenation interpolates `__FILE__` as written.
    assert_eq!(fs::read_to_string(dir.join("sub/t.rb")).unwrap(), "x = \"#{__FILE__}top\"\n");
    let warning =
        format!("Style/Copyright: An AutocorrectNotice must be defined in your RuboCop config (from file: {abs})");
    let err = text(&out.stderr);
    assert!(err.ends_with(&format!("\n2 warnings:\n{warning}\n{warning}\n")), "{err}");
    assert_eq!(err.matches(&warning).count(), 4, "{err}");
    assert_eq!(out.status.code(), Some(0));
    let _ = fs::remove_dir_all(&dir);
}

/// inherit_gem: the rubocop gem is refused (ConfigLoaderResolver's ArgumentError), and a gem that
/// is not installed gets gem_config_path's `Unable to find gem ...` with RubyGems' message.
#[test]
fn inherit_gem_errors_worded_like_rubocop() {
    let dir = scratch("inherit-gem");
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    fs::write(dir.join(".rubocop.yml"), "inherit_gem:\n  rubocop: config/default.yml\n").unwrap();
    let out = rbcop(&dir, &["-f", "s", "a.rb"]);
    assert_eq!(text(&out.stderr), "can't inherit configuration from the rubocop gem\n");
    assert_eq!(out.status.code(), Some(2));
    fs::write(dir.join(".rubocop.yml"), "inherit_gem:\n  nonexistent_gem_xyz: x.yml\n").unwrap();
    let out = rbcop(&dir, &["-f", "s", "a.rb"]);
    let stderr = text(&out.stderr);
    // Without a ruby on PATH there is no RubyGems message to compare.
    if !stderr.contains("cannot run ruby") {
        assert!(
            stderr.starts_with(
                "Unable to find gem nonexistent_gem_xyz; is the gem installed? Could not find 'nonexistent_gem_xyz' (>= 0)"
            ),
            "{stderr}"
        );
    }
    assert_eq!(out.status.code(), Some(2));
    let _ = fs::remove_dir_all(&dir);
}

/// --init (InitDotfile), recorded with RuboCop 1.91: writes the commented template and says where;
/// a second run finds the file and fails (exit 2).
#[test]
fn init_writes_rubocop_yml_once() {
    let dir = scratch("init");
    fs::remove_file(dir.join(".rubocop.yml")).unwrap();
    let out = rbcop(&dir, &["--init"]);
    let path = rbcop::config::ruby_path(&dir.join(".rubocop.yml"));
    assert_eq!(text(&out.stdout), format!("Writing new .rubocop.yml to {path}\n"));
    assert_eq!(out.status.code(), Some(0));
    let written = fs::read_to_string(dir.join(".rubocop.yml")).unwrap();
    assert!(written.starts_with("# The behavior of RuboCop can be controlled via the .rubocop.yml\n"));
    assert!(written.ends_with("#\n# See https://docs.rubocop.org/rubocop/configuration\n"));
    assert_eq!(written.lines().count(), 10);
    let out = rbcop(&dir, &["--init"]);
    assert_eq!(text(&out.stderr), format!(".rubocop.yml already exists at {path}\n"));
    assert_eq!(out.status.code(), Some(2));
    let _ = fs::remove_dir_all(&dir);
}

/// -h under colour (CLICOLOR_FORCE=1 rubocop -h): the banner and section headings are bright,
/// unless --no-color is on the command line.
#[test]
fn help_headings_are_bright_when_coloured() {
    let dir = scratch("help");
    let run = |args: &[&str]| {
        common::command(env!("CARGO_BIN_EXE_rbcop"))
            .args(args)
            .env("CLICOLOR_FORCE", "1")
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    let out = text(&run(&["-h"]).stdout);
    assert!(
        out.starts_with("\x1b[1mUsage: rubocop [options] [file1, file2, ...]\x1b[0m\n\n\x1b[1mBasic Options\x1b[0m:\n")
    );
    assert_eq!(out.matches("\x1b[").count(), 24);
    assert!(!text(&run(&["-h", "--no-color"]).stdout).contains('\x1b'));
    let _ = fs::remove_dir_all(&dir);
}

/// Lint/SelfAssignment with AllowRBSInlineAnnotation associates comments once per file, not once
/// per offense (20,000 offenses took 36 s of CPU when each one walked the whole file; 40,000
/// quadruple that, so a loaded machine still separates the two).
#[test]
fn self_assignment_rbs_annotation_is_linear() {
    let dir = scratch("self-assignment-rbs");
    fs::write(
        dir.join(".rubocop.yml"),
        "AllCops:\n  NewCops: disable\nLint/SelfAssignment:\n  AllowRBSInlineAnnotation: true\n",
    )
    .unwrap();
    fs::write(dir.join("a.rb"), format!("a = 1\n{}", "a = a\n".repeat(40_000))).unwrap();
    let t0 = std::time::Instant::now();
    let out = rbcop(&dir, &["--only", "Lint/SelfAssignment", "-f", "q", "a.rb"]);
    assert!(t0.elapsed() < std::time::Duration::from_secs(60), "took {:?}", t0.elapsed());
    assert!(text(&out.stdout).ends_with("1 file inspected, 40000 offenses detected\n"));
    let _ = fs::remove_dir_all(&dir);
}

/// JUnit lists Lint/Syntax as RuboCop's Registry#enabled does (Config#enable_cop? is always true
/// for it), under --disable-all-cops and with the Lint department disabled.
#[test]
fn junit_lists_lint_syntax_when_cops_are_disabled() {
    let dir = scratch("junit-syntax");
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    let out = text(&rbcop(&dir, &["--disable-all-cops", "-f", "ju", "a.rb"]).stdout);
    assert_eq!(
        out,
        "<?xml version='1.0'?>\n<testsuites>\n  <testsuite name='rubocop' tests='1' failures='0'>\n    \
         <testcase classname='a' name='Lint/Syntax'/>\n  </testsuite>\n</testsuites>\n"
    );
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\nLint:\n  Enabled: false\n").unwrap();
    let out = text(&rbcop(&dir, &["-f", "ju", "a.rb"]).stdout);
    assert!(out.contains("<testcase classname='a' name='Lint/Syntax'/>"));
    assert!(!out.contains("name='Lint/AmbiguousOperator'"));
    let _ = fs::remove_dir_all(&dir);
}

/// A config regexp with catastrophic backtracking (fancy-regex path) on a 100k-character name stays
/// within one bounded retry budget per match instead of len * 100k steps.
#[test]
fn backtracking_config_regexp_on_a_long_name_is_bounded() {
    let dir = scratch("backtracking-long");
    fs::write(
        dir.join(".rubocop.yml"),
        "AllCops:\n  NewCops: disable\nNaming/VariableName:\n  AllowedPatterns:\n    - '(a|aa)+(?=c)'\n",
    )
    .unwrap();
    fs::write(dir.join("a.rb"), format!("{}B = 1\n", "a".repeat(100_000))).unwrap();
    let t0 = std::time::Instant::now();
    let out = rbcop(&dir, &["--only", "Naming/VariableName", "-f", "q", "a.rb"]);
    assert!(t0.elapsed() < std::time::Duration::from_secs(30), "took {:?}", t0.elapsed());
    assert!(text(&out.stdout).ends_with("1 file inspected, 1 offense detected\n"), "{}", text(&out.stdout));
    let _ = fs::remove_dir_all(&dir);
}

/// The corpus gates fail loudly when the binary they test is missing, lists no cops (#163) or fails,
/// and when there was nothing to compare. A
/// missing binary once produced an empty cop list, filtered both sides to nothing and reported
/// `all corpora match`. `cargo` is stubbed so the scripts' rebuild cannot restore the binary.
#[cfg(unix)] // Unix modes or shell-script stubs
#[test]
fn gate_scripts_fail_without_a_binary_or_cops() {
    let dir = scratch("gate-scripts");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let stubs = dir.join("bin");
    fs::create_dir_all(stubs.join("release")).unwrap();
    fs::write(stubs.join("cargo"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(stubs.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
    // compare.sh checks RuboCop before the binary: a stub of the targeted release and its pinned
    // gems (`-V`, scripts/rubocop.sh) keeps the test independent of whether RuboCop is installed.
    let stub_rubocop = stubs.join("rubocop-stub");
    let verbose = stubs.join("verbose.txt");
    let write_verbose = |rails: Option<&str>| {
        use rbcop::config::*;
        let mut v = format!(
            "{RUBOCOP_VERSION} (using Parser {PARSER_VERSION}, Prism {PRISM_VERSION}, rubocop-ast \
             {RUBOCOP_AST_VERSION}, analyzing as Ruby 3.4, running on ruby {RUBY_VERSION}) [x86_64-linux]\n"
        );
        // Not the plugins that only configure another's cops: scripts/rubocop.sh does not load them.
        let loaded =
            |p: &&rbcop::helpers::cop_registry::NativePlugin| rbcop::config::object_rules::upstream(p.gem).is_none();
        for p in rbcop::helpers::cop_registry::NATIVE_PLUGINS.iter().filter(loaded) {
            let version = rails.filter(|_| p.gem == "rubocop-rails").unwrap_or(p.version);
            v += &format!("  - {} {version}\n", p.gem);
        }
        fs::write(&verbose, v).unwrap();
    };
    write_verbose(None);
    fs::write(
        &stub_rubocop,
        format!(
            "#!/bin/sh\n[ \"$1\" = -V ] && exec cat {}\n[ \"$1\" = -A ] && exit 2\necho {}\n",
            rbcop::config::ruby_path(&verbose),
            rbcop::config::RUBOCOP_VERSION
        ),
    )
    .unwrap();
    fs::set_permissions(&stub_rubocop, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", stubs.display(), std::env::var("PATH").unwrap_or_default());
    let run = |script: &str, args: &[&str]| {
        let out = std::process::Command::new("sh")
            .arg(root.join("scripts").join(script))
            .args(args)
            .env("PATH", &path)
            .env("CARGO_TARGET_DIR", &stubs)
            .env("RUBOCOP", &stub_rubocop)
            .env_remove("RUBOCOP_EXPECTED")
            .env("RBCOP_CORPUS", &dir)
            .env("RBCOP_ORACLE", &dir)
            .env("TMPDIR", &dir)
            .env_remove("ALLOW_EMPTY_ORACLE")
            .current_dir(&dir)
            .output()
            .unwrap();
        (out.status.code(), text(&out.stdout), text(&out.stderr))
    };
    // No binary at all.
    let (code, out, err) = run("check-cops.sh", &["all", "specs"]);
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains("rbcop does not run as"), "{out}{err}");
    assert!(!out.contains("all corpora match"), "{out}");
    // A binary that runs but implements no cops.
    let fake = stubs.join("release/rbcop");
    fs::write(&fake, "#!/bin/sh\n[ \"$1\" = --version ] && echo 0.0.0\nexit 0\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    for (script, args) in [("check-cops.sh", &["all", "specs"][..]), ("compare.sh", &["."][..])] {
        let (code, out, err) = run(script, args);
        assert_eq!(code, Some(1), "{script}: {out}{err}");
        assert!(err.contains("no cops from"), "{script}: {out}{err}");
    }
    // An explicitly empty cop list.
    let (code, _, err) = run("check-cops.sh", &["", "specs"]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("empty cop list"), "{err}");
    // From here on rbcop reports exactly the oracle's offense, and fails besides.
    let stub = |body: &str| {
        let script = format!("#!/bin/sh\n[ \"$1\" = --version ] && exit 0\n{body}\n");
        fs::write(&fake, script).unwrap();
    };
    let shown = rbcop::config::ruby_path(&dir);
    let offense = |file: &str| format!("{shown}/{file}:1:1:1:2: C: Style/Foo: Bar.");
    let crash = "An error occurred while Style/Baz cop was inspecting";
    fs::create_dir_all(dir.join("specs")).unwrap();
    fs::write(dir.join("specs/a.rb"), "x\n").unwrap();
    fs::write(dir.join("specs.txt"), format!("{}\n", offense("specs/a.rb"))).unwrap();
    let same = format!("echo '{}'", offense("specs/a.rb"));
    let check = |cop: &str| run("check-cops.sh", &[cop, "specs"]);
    stub(&format!("{same}\nexit 1"));
    assert_eq!(check("Style/Foo").0, Some(0));
    // A cop error of rbcop's own, unless RuboCop has it too (the oracle's .crashes).
    stub(&format!("{same}\necho '{crash} {shown}/specs/a.rb:1:0.' >&2\nexit 2"));
    let (code, out, err) = check("Style/Foo");
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains("cop error RuboCop does not have: Style/Baz"), "{out}{err}");
    fs::write(dir.join("specs.txt.crashes"), format!("Style/Baz\t{shown}/specs/a.rb\n")).unwrap();
    assert_eq!(check("Style/Foo").0, Some(0));
    // An error or a crash of the run itself.
    for (body, message) in [("echo oops >&2\nexit 2", "exit status 2: oops"), ("exit 101", "exit status 101")] {
        stub(&format!("{same}\n{body}"));
        let (code, out, err) = check("Style/Foo");
        assert_eq!(code, Some(1), "{out}{err}");
        assert!(err.contains(message), "{out}{err}");
    }
    // Nothing to compare.
    stub("exit 0");
    let (code, out, err) = check("Style/Other");
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains("nothing was compared"), "{out}{err}");
    let (code, out, err) = run("check-autocorrect.sh", &["Style/Other", "specs"]);
    assert_eq!(code, Some(1), "{out}{err}");
    let (code, _, err) = run("check-autocorrect.sh", &["Style/Foo", "missing"]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("missing.txt is missing"), "{err}");
    // Both tools fail under -A.
    fs::create_dir_all(dir.join("cold/Style_Foo/v")).unwrap();
    fs::write(dir.join("cold/Style_Foo/v/.rubocop.yml"), "").unwrap();
    fs::write(dir.join("cold.txt"), format!("{}\n", offense("cold/Style_Foo/v/a.rb"))).unwrap();
    fs::write(dir.join("cold.txt.crashes"), "").unwrap();
    stub(&format!("[ \"$1\" = -A ] && exit 2\necho '{}'", offense("cold/Style_Foo/v/a.rb")));
    let (code, out, err) = run("check-cold.sh", &[]);
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains("Style_Foo/v: -A: rubocop exited 2, rbcop 2"), "{out}{err}");
    // Both tools reject the config: nothing was compared, not "identical". Then a run that works.
    let rubocop = fs::read_to_string(&stub_rubocop).unwrap();
    let cops = "[ \"$1\" = --show-cops ] && printf 'Style/Foo:\\n' && exit 0";
    let rejects = "case \" $* \" in *\" --format \"*) echo 'Error: bad config' >&2; exit 2;; esac";
    fs::write(&stub_rubocop, rubocop.replacen('\n', &format!("\n{rejects}\n"), 1)).unwrap();
    stub(&format!("{cops}\necho 'Error: bad config' >&2\nexit 2"));
    for args in [&["."][..], &["--project-config", "."]] {
        let (code, out, err) = run("compare.sh", args);
        assert_eq!(code, Some(1), "{out}{err}");
        assert!(!out.contains("identical"), "{out}{err}");
        for tool in ["rubocop: exit status 2: Error: bad config", "rbcop: exit status 2: Error: bad config"] {
            assert!(err.contains(tool), "{out}{err}");
        }
    }
    let found = format!("echo '{shown}/a.rb:1:1: C: Style/Foo: Bar.'\nexit 1");
    let works = format!("case \" $* \" in *\" --format \"*) {};; esac", found.replace('\n', "; "));
    fs::write(&stub_rubocop, rubocop.replacen('\n', &format!("\n{works}\n"), 1)).unwrap();
    stub(&format!("{cops}\n{found}"));
    let (code, out, err) = run("compare.sh", &["."]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("1 offenses   rbcop: 1 offenses") || out.contains("identical"), "{out}{err}");
    fs::write(&stub_rubocop, rubocop).unwrap();
    // A RuboCop whose plugin (or Parser, Prism, rubocop-ast) differs from the pins (#726).
    write_verbose(Some("2.37.0"));
    let (code, _, err) = run("compare.sh", &["."]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("-V does not match the pinned gems"), "{err}");
    assert!(err.contains("found:    parser:") && err.contains("rubocop-rails:2.37.0"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

/// scripts/oracle.sh keeps a recording only of a run that got through every file: RuboCop exits 1
/// both for offenses and for an exception it does not rescue (SystemStackError), and such a part of
/// a recording once passed for a whole one. A pair in config/oracle-aborts.tsv is recorded with the
/// cop excluded on the file and listed in .crashes, and check-autocorrect.sh leaves the file out.
/// RuboCop is a stub here; the next test runs the real one.
#[cfg(unix)] // Unix modes or shell-script stubs
#[test]
fn oracle_recordings_are_complete_or_rejected() {
    use rbcop::config::*;
    let dir = scratch("oracle");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tree = dir.join("tree");
    for file in [
        "Cargo.toml",
        "config/oracle-aborts.tsv",
        "docs/plugins.md",
        "scripts/autocorrect-skip.txt",
        "scripts/check-autocorrect.sh",
        "scripts/oracle.sh",
        "scripts/oracle_formatter.rb",
        "scripts/rbcop.sh",
        "scripts/rubocop.sh",
        "src/config/mod.rs",
    ] {
        fs::create_dir_all(tree.join(file).parent().unwrap()).unwrap();
        fs::copy(root.join(file), tree.join(file)).unwrap();
    }
    let script = |path: PathBuf, body: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let mut verbose = format!(
        "{RUBOCOP_VERSION} (using Parser {PARSER_VERSION}, Prism {PRISM_VERSION}, rubocop-ast \
         {RUBOCOP_AST_VERSION}, analyzing as Ruby 3.4, running on ruby {RUBY_VERSION}) [x86_64-linux]\n"
    );
    // As in gate_scripts_fail_without_a_binary_or_cops: not the plugins scripts/rubocop.sh does not load.
    let loaded = |p: &&rbcop::helpers::cop_registry::NativePlugin| object_rules::upstream(p.gem).is_none();
    for p in rbcop::helpers::cop_registry::NATIVE_PLUGINS.iter().filter(loaded) {
        verbose += &format!("  - {} {}\n", p.gem, p.version);
    }
    fs::write(dir.join("verbose.txt"), verbose).unwrap();
    let shown = dir.display().to_string();
    // `-c <config>` comes first in both calls of oracle.sh. The plugin's cop is known to plugin.yml only.
    let stub = |body: &str| {
        let fixed = format!(
            "case \"$1 $3\" in\n'--version '*) echo {RUBOCOP_VERSION}; exit;;\n-V*) exec cat {shown}/verbose.txt;;\n\
             *' --show-cops') case $2 in */plugin.yml) exit 0;; *) exit 2;; esac;;\nesac\n\
             [ \"$1\" = -c ] && echo \"$2\" > {shown}/config-path && cp \"$2\" {shown}/config-used"
        );
        script(dir.join("bin/rubocop"), &format!("{fixed}\n{body}"));
    };
    script(dir.join("bin/cargo"), "exit 0");
    script(dir.join("bin/release/rbcop"), "exit 0");
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let run = |name: &str, args: &[&str], config: &str| {
        let mut cmd = std::process::Command::new("sh");
        cmd.arg(tree.join("scripts").join(name)).args(args).current_dir(&dir).env("PATH", &path);
        for name in
            ["RUBOCOP", "RUBOCOP_EXPECTED", "RUBOCOP_EXPECTED_DEPS", "ONLY", "MODE", "LIMIT", "ALLOW_EMPTY_ORACLE"]
        {
            cmd.env_remove(name);
        }
        let out = cmd
            .env("CARGO_TARGET_DIR", dir.join("bin"))
            .env("CONFIG", dir.join(config))
            .env("RBCOP_CORPUS", &dir)
            .env("RBCOP_ORACLE", &dir)
            .env("OUT", dir.join("out"))
            .output()
            .unwrap();
        (out.status.code(), text(&out.stdout), text(&out.stderr))
    };
    let listed = "app/controllers/admin/disputes/strikes_controller.rb";
    for corpus in ["small", "mastodon"] {
        fs::create_dir_all(dir.join(corpus).join(listed).parent().unwrap()).unwrap();
        fs::write(dir.join(corpus).join(listed), "x\n").unwrap();
    }
    for config in ["plain.yml", "plugin.yml"] {
        fs::write(dir.join(config), "AllCops:\n  NewCops: enable\n").unwrap();
    }
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
    let small = format!("{shown}/small.txt");
    let oracle = |config: &str| run("oracle.sh", &["small", &small], config);
    let offenses = "echo b; echo a";
    let cop_error = format!("echo 'An error occurred while Style/Foo cop was inspecting {shown}/small/a.rb:1:0.' >&2");

    // Offenses and a cop error, every file reported: recorded with the config as given.
    stub(&format!("{offenses}\n{cop_error}\necho '2 2' > \"$RBCOP_ORACLE_RUN\"\nexit 1"));
    let (code, out, err) = oracle("plain.yml");
    assert_eq!((code, err.as_str()), (Some(0), ""), "{out}");
    assert_eq!(read("small.txt"), "a\nb\n");
    assert_eq!(read("small.txt.crashes"), format!("Style/Foo\t{shown}/small/a.rb\n"));
    assert_eq!(read("config-path"), format!("{shown}/plain.yml\n"));
    assert_eq!(out, format!("2 offenses recorded in {small}\n1 cop crashes recorded in {small}.crashes\n"));

    // Runs that ended early leave no recording, not even the previous one.
    let exception = "/g/base.rb:255:in 'Parser::Base#next_token': stack level too deep (SystemStackError)";
    let short = "printf '3 1\\n/c/bad.rb\\n' > \"$RBCOP_ORACLE_RUN\"";
    for (body, messages) in [
        (format!("{short}\necho \"{exception}\" >&2\nexit 1"), &["exit status 1, 1 of 3", exception, "/c/bad.rb"][..]),
        (format!("{short}\nexit 1"), &["exit status 1, 1 of 3", "/c/bad.rb"]),
        (format!("echo '3 3' > \"$RBCOP_ORACLE_RUN\"\necho \"{exception}\" >&2\nexit 1"), &["3 of 3", exception]),
        // Killed: the formatter wrote nothing.
        ("kill -9 $$".to_string(), &["exit status 137, 0 of ? files"]),
        ("echo 'Error: bad config' >&2\nexit 2".to_string(), &["exit status 2", "Error: bad config"]),
    ] {
        fs::write(&small, "stale\n").unwrap();
        fs::write(format!("{small}.crashes"), "stale\n").unwrap();
        stub(&format!("{offenses}\n{body}"));
        let (code, out, err) = oracle("plain.yml");
        assert_eq!((code, out.as_str()), (Some(1), ""), "{body}: {err}");
        for message in messages {
            assert!(err.contains(message), "{body}: {err}");
        }
        let left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("small."))
            .collect();
        assert_eq!(left, ["small.txt.err"], "{body}");
    }

    // A listed pair: the cop is excluded on that file, wherever the corpus is, and recorded as a crash.
    let cop = "Discourse/Plugins/CallRequiresPlugin";
    let mastodon = |config: &str| run("oracle.sh", &["mastodon", &format!("{shown}/mastodon.txt")], config);
    stub(&format!("{offenses}\necho '2 2' > \"$RBCOP_ORACLE_RUN\"\nexit 1"));
    let (code, out, err) = mastodon("plugin.yml");
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(
        read("config-used"),
        format!(
            "inherit_from: '{shown}/plugin.yml'\n{cop}:\n  inherit_mode:\n    merge:\n      - Exclude\n  \
             Exclude:\n    - '{shown}/mastodon/{listed}'\n"
        )
    );
    assert_eq!(read("mastodon.txt.crashes"), format!("{cop}\t{shown}/mastodon/{listed}\n"));
    // A config without the plugin does not know the cop: nothing to leave out.
    let (code, out, err) = mastodon("plain.yml");
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(read("config-path"), format!("{shown}/plain.yml\n"));
    assert_eq!(read("mastodon.txt.crashes"), "");

    // check-autocorrect.sh leaves the file out where the cop runs, and only there.
    fs::write(dir.join("mastodon.txt"), format!("{shown}/mastodon/{listed}:1:1:1:2: C: Style/Foo: Bar.\n")).unwrap();
    stub("exit 0");
    let (code, out, err) = run("check-autocorrect.sh", &[&format!("Style/Foo,{cop}"), "mastodon"], "plugin.yml");
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains("nothing was compared"), "{out}{err}");
    let (code, out, err) = run("check-autocorrect.sh", &["Style/Foo", "mastodon"], "plugin.yml");
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("files     1"), "{out}{err}");
    // And it does not take an aborted run for one that matches.
    stub(&format!("echo \"{exception}\" >&2\nexit 1"));
    let (code, out, err) = run("check-autocorrect.sh", &["Style/Foo", "mastodon"], "plugin.yml");
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains("ended early") && err.contains(exception), "{out}{err}");

    // A listed file the corpus does not have.
    fs::remove_file(dir.join("mastodon").join(listed)).unwrap();
    stub("exit 0");
    let (code, out, err) = mastodon("plugin.yml");
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(err.contains(&format!("oracle-aborts.tsv lists {listed}, which is not in")), "{out}{err}");
    assert!(!dir.join("mastodon.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

/// The abort config/oracle-aborts.tsv lists, with RuboCop itself: Discourse/Plugins/CallRequiresPlugin
/// finds the controller's own file when it looks for the parent's and recurses until SystemStackError
/// ends the run. rbcop reports a cop error there and inspects the other files (docs/known-gaps.md).
#[cfg(unix)] // shell scripts
#[test]
fn a_controller_found_as_its_own_parent_ends_rubocops_run_only() {
    let dir = scratch("own-parent");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let config = root.join("config/all-cops-discourse.yml");
    let cops = "Discourse/Plugins/CallRequiresPlugin,Layout/ExtraSpacing";
    let strikes = "app/controllers/admin/disputes/strikes_controller.rb";
    for corpus in ["other", "mastodon"] {
        let corpus = dir.join(corpus);
        fs::create_dir_all(corpus.join(strikes).parent().unwrap()).unwrap();
        fs::write(
            corpus.join(strikes),
            "class Admin::Disputes::StrikesController < Disputes::StrikesController\nend\n",
        )
        .unwrap();
        // Only the last segment is the same: an ordinary offense.
        fs::write(
            corpus.join("app/controllers/kid_controller.rb"),
            "class KidController < Other::KidController\nend\n",
        )
        .unwrap();
        fs::write(corpus.join("z.rb"), "x  = 1\n").unwrap();
    }
    let recorded = |corpus: &str| {
        let at = rbcop::config::ruby_path(&dir.join(corpus));
        format!(
            "{at}/app/controllers/kid_controller.rb:1:1:2:3: C: Discourse/Plugins/CallRequiresPlugin: Use \
             `requires_plugin` in controllers to prevent routes from being accessible when plugin is disabled.\n\
             {at}/z.rb:1:2:1:2: C: [Correctable] Layout/ExtraSpacing: Unnecessary spacing detected.\n"
        )
    };

    let config_arg = config.to_str().unwrap();
    let args = ["--cache", "false", "--config", config_arg, "--only", cops, "-f", "rbcop-oracle", "."];
    let out = rbcop(&dir.join("other"), &args);
    assert_eq!((out.status.code(), text(&out.stdout)), (Some(1), recorded("other")), "{}", text(&out.stderr));
    let mut errors: Vec<String> =
        text(&out.stderr).lines().filter(|l| l.starts_with("An error")).map(String::from).collect();
    errors.dedup(); // the list at the end of the run repeats it
    let at = rbcop::config::ruby_path(&dir.join("other"));
    assert_eq!(
        errors,
        [format!(
            "An error occurred while Discourse/Plugins/CallRequiresPlugin cop was inspecting {at}/{strikes}:1:0."
        )]
    );

    let oracle = |corpus: &str| {
        let mut cmd = common::command("sh");
        for name in ["RUBOCOP", "RUBOCOP_EXPECTED", "RUBOCOP_EXPECTED_DEPS"] {
            cmd.env_remove(name);
        }
        let txt = dir.join(format!("{corpus}.txt"));
        let out = cmd
            .arg(root.join("scripts/oracle.sh"))
            .args([&dir.join(corpus), &txt])
            .env("HOME", &dir)
            .env("CONFIG", &config)
            .env("ONLY", cops)
            .output()
            .unwrap();
        (out.status.code(), text(&out.stderr), txt)
    };
    let (code, err, txt) = oracle("other");
    // scripts/rubocop.sh wants RuboCop and every plugin at the pinned versions, as CI has them.
    if err.contains("RuboCop does not run as") || err.contains("(set RUBOCOP, ") || err.contains(" -V ") {
        assert!(std::env::var_os("RBCOP_REQUIRE_RUBOCOP").is_none(), "{err}");
        return;
    }
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("stack level too deep (SystemStackError)") && err.contains(strikes), "{err}");
    assert!(!txt.exists() && !dir.join("other.txt.crashes").exists(), "{err}");

    let (code, err, txt) = oracle("mastodon");
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(fs::read_to_string(txt).unwrap(), recorded("mastodon"));
    let at = rbcop::config::ruby_path(&dir.join("mastodon"));
    assert_eq!(
        fs::read_to_string(dir.join("mastodon.txt.crashes")).unwrap(),
        format!("Discourse/Plugins/CallRequiresPlugin\t{at}/{strikes}\n")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// The gem set GitHub CI installs (.github/workflows/ci.yml GEMS) and its Ruby (.ruby-version) are
/// the ones `-V` names (src/config/mod.rs) and docs/plugins.md pins, which the oracle host's
/// scripts/rubocop.sh checks (#726).
#[test]
fn ci_gems_match_the_pinned_versions() {
    use rbcop::config::*;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap();
    let gems: Vec<&str> = ci
        .split("GEMS: >-\n")
        .nth(1)
        .unwrap()
        .lines()
        .take_while(|l| l.starts_with("    "))
        .flat_map(str::split_whitespace)
        .collect();
    let docs = fs::read_to_string(root.join("docs/plugins.md")).unwrap();
    let mut pins = vec![
        ("rubocop".to_string(), RUBOCOP_VERSION),
        ("parser".to_string(), PARSER_VERSION),
        ("prism".to_string(), PRISM_VERSION),
        ("rubocop-ast".to_string(), RUBOCOP_AST_VERSION),
    ];
    for p in rbcop::helpers::cop_registry::NATIVE_PLUGINS {
        assert!(docs.contains(&format!("\n| {} | {} |", p.gem, p.version)), "docs/plugins.md: {}", p.gem);
        pins.push((p.gem.to_string(), p.version));
    }
    for (gem, version) in pins {
        assert!(gems.contains(&format!("{gem}:{version}").as_str()), "ci.yml GEMS lacks {gem}:{version}: {gems:?}");
    }
    let ruby = fs::read_to_string(root.join(".ruby-version")).unwrap();
    assert_eq!(ruby.trim(), RUBY_VERSION);
}

/// The corpus tier of ci.sh judges a commit, so it refuses a checkout with uncommitted changes:
/// check-generated.sh once repaired a stale file in the nightly's checkout, and the next night
/// passed the commit that had failed.
#[cfg(unix)] // Unix modes or shell-script stubs
#[test]
fn ci_corpus_tier_refuses_uncommitted_changes() {
    let dir = scratch("ci-dirty");
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/ci.sh"), dir.join("scripts/ci.sh")).unwrap();
    // Reaching cargo is as far as this test goes.
    fs::write(dir.join("bin/cargo"), "#!/bin/sh\necho reached cargo\nexit 7\n").unwrap();
    fs::set_permissions(dir.join("bin/cargo"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(dir.join("table.bin"), "old").unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "x"]);
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let run = |corpus: bool, allow: bool| {
        let mut cmd = std::process::Command::new("sh");
        cmd.arg("scripts/ci.sh").current_dir(&dir).env("PATH", &path);
        for name in ["RBCOP_CORPUS", "RBCOP_ORACLE", "ALLOW_DIRTY"] {
            cmd.env_remove(name);
        }
        if corpus {
            cmd.env("RBCOP_CORPUS", &dir).env("RBCOP_ORACLE", &dir);
        }
        if allow {
            cmd.env("ALLOW_DIRTY", "1");
        }
        let out = cmd.output().unwrap();
        (out.status.code(), text(&out.stdout), text(&out.stderr))
    };
    let reached = (Some(7), "reached cargo\n".to_string(), String::new());
    assert_eq!(run(true, false), reached);
    fs::write(dir.join("table.bin"), "new").unwrap();
    let (code, out, err) = run(true, false);
    assert_eq!((code, out.as_str()), (Some(1), ""), "{err}");
    assert!(err.contains("uncommitted changes") && err.contains("table.bin"), "{err}");
    assert_eq!(run(true, true), reached);
    assert_eq!(run(false, false), reached);
    let _ = fs::remove_dir_all(&dir);
}

/// Deliberate difference: -a/-A never writes a file that resolves outside the project (the working
/// directory and the command-line paths). The file is reported as without -a, with one warning.
fn assert_refused(dir: &Path, outside_file: &Path, shown: &str, args: &[&str]) {
    let plain = rbcop(dir, &[SPACING, args].concat());
    for flag in ["-a", "-A"] {
        let out = rbcop(dir, &[&[flag], SPACING, args].concat());
        assert_eq!(fs::read_to_string(outside_file).unwrap(), "x  =  1\n", "{flag}");
        assert_eq!(text(&out.stdout), text(&plain.stdout), "{flag}");
        assert!(!text(&out.stdout).contains("[Corrected]"), "{flag}");
        assert_eq!(out.status.code(), Some(1), "{flag}");
        let real = outside_file.canonicalize().unwrap();
        let warning = format!(
            "rbcop: not autocorrecting {shown}: it resolves to {}, outside the project\n",
            rbcop::config::ruby_path(&real)
        );
        assert_eq!(text(&out.stderr), warning, "{flag}");
    }
}

/// Correcting needs only search (x) permission on the directories down to the file, as RuboCop's
/// path-based write does: a directory that cannot be listed (mode 0300), as an intermediate
/// directory, as the file's own directory, or as the working directory, is no obstacle.
#[cfg(unix)] // Unix modes or shell-script stubs
#[test]
fn autocorrect_writes_through_unreadable_directories() {
    if root() {
        return;
    }
    let dir = scratch("noread");
    fs::create_dir_all(dir.join("sub/deep")).unwrap();
    for f in ["sub/a.rb", "sub/b.rb", "sub/deep/c.rb"] {
        fs::write(dir.join(f), "x  =  1\n").unwrap();
    }
    for d in ["sub/deep", "sub"] {
        fs::set_permissions(dir.join(d), fs::Permissions::from_mode(0o300)).unwrap();
    }
    let mut args = vec!["-a"];
    args.extend(SPACING);
    let mut outs = vec![];
    for (cwd, file) in [(dir.clone(), "sub/a.rb"), (dir.clone(), "sub/deep/c.rb"), (dir.join("sub"), "b.rb")] {
        let mut a = args.clone();
        a.push(file);
        outs.push(rbcop(&cwd, &a));
    }
    for d in ["sub", "sub/deep"] {
        fs::set_permissions(dir.join(d), fs::Permissions::from_mode(0o755)).unwrap();
    }
    for out in outs {
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert!(text(&out.stdout).contains("[Corrected]"), "{}", text(&out.stdout));
    }
    for f in ["sub/a.rb", "sub/b.rb", "sub/deep/c.rb"] {
        assert_eq!(fs::read_to_string(dir.join(f)).unwrap(), "x = 1\n", "{f}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn autocorrect_refuses_symlinked_dir_outside_project() {
    let dir = scratch("escape-dir");
    let outside = scratch("escape-dir-outside");
    fs::write(outside.join("o.rb"), "x  =  1\n").unwrap();
    symlink(&outside, dir.join("ext")).unwrap();
    assert_refused(&dir, &outside.join("o.rb"), "ext/o.rb", &[]);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn autocorrect_refuses_symlinked_file_outside_project() {
    let dir = scratch("escape-file");
    let outside = scratch("escape-file-outside");
    fs::write(outside.join("o.rb"), "x  =  1\n").unwrap();
    symlink(outside.join("o.rb"), dir.join("l.rb")).unwrap();
    assert_refused(&dir, &outside.join("o.rb"), "l.rb", &[]);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

/// Paths given explicitly may lie outside the working directory; `..` that stays inside and a
/// symlink that resolves inside are corrected as usual.
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn autocorrect_writes_explicit_and_inside_paths() {
    let dir = scratch("inside");
    let outside = scratch("inside-outside");
    fs::create_dir_all(outside.join("d")).unwrap();
    for f in [outside.join("o.rb"), outside.join("d/o.rb")] {
        fs::write(f, "x  =  1\n").unwrap();
    }
    fs::create_dir_all(dir.join("lib/sub")).unwrap();
    for f in ["lib/a.rb", "lib/sub/b.rb", "c.rb"] {
        fs::write(dir.join(f), "x  =  1\n").unwrap();
    }
    symlink("lib", dir.join("alias")).unwrap();
    let (o, d) = (outside.join("o.rb"), outside.join("d"));
    let mut args = vec!["-a"];
    args.extend(SPACING);
    args.extend([o.to_str().unwrap(), d.to_str().unwrap(), "alias/a.rb", "lib/sub/../../c.rb", "lib/sub/b.rb"]);
    let out = rbcop(&dir, &args);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(!text(&out.stderr).contains("not autocorrecting"), "{}", text(&out.stderr));
    for f in [o, outside.join("d/o.rb"), dir.join("lib/a.rb"), dir.join("c.rb"), dir.join("lib/sub/b.rb")] {
        assert_eq!(fs::read_to_string(&f).unwrap(), "x = 1\n", "{}", f.display());
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

/// A directive naming an ambiguous bare cop (AmbiguousCopName) makes every add_offense raise.
/// RuboCop's VariableForce cops run as one force, so only the first hook to add an offense errors,
/// without a location (#471). Expected cops recorded from RuboCop 1.91.
#[test]
fn ambiguous_directive_errors_once_for_the_variable_force() {
    let dir = scratch("forceerror");
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: enable\n  SuggestExtensions: false\n").unwrap();
    let head = "# frozen_string_literal: true\n\n# rubocop:disable SelfAssignment\n";
    let cases = [
        ("a.rb", format!("{head}def f(a)\n  x = 1\n  [1].each {{ |b| 1 }}\nend\n"), "Lint/UnusedBlockArgument"),
        ("b.rb", "x = 1 # rubocop:disable SelfAssignment\n".to_string(), "Lint/UselessAssignment"),
        (
            "c.rb",
            format!("{head}def g(a, _b)\n  _b\nend\n\ndef h(c)\n  d = 1\n  [1].each do |d|\n    e = 2\n  end\nend\n"),
            "Lint/UnderscorePrefixedVariableName",
        ),
        ("d.rb", format!("{head}def m\n  y = 1\n  [1].each {{ |y| p y }}\n  z = 2\nend\n"), "Lint/UselessAssignment"),
    ];
    for (name, source, cop) in cases {
        fs::write(dir.join(name), source).unwrap();
        let out = rbcop(&dir, &[name]);
        let force: Vec<String> = text(&out.stderr)
            .lines()
            .filter(|l| {
                l.starts_with("An error occurred while ")
                    && ["Lint/Shadow", "Lint/Underscore", "Lint/Unused", "Lint/Useless"].iter().any(|c| l.contains(c))
            })
            .map(String::from)
            .collect();
        let want =
            format!("An error occurred while {cop} cop was inspecting {}.", rbcop::config::ruby_path(&dir.join(name)));
        // The run ends at the file: no error summary.
        assert_eq!(force, [want], "{name}");
        assert_eq!(out.status.code(), Some(2), "{name}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// List settings given as a YAML String (#474) or set to `~` (#500): where RuboCop's cop reads them bare and then calls
/// an Array-only method (`map`, `any?`, `+`, `-`, `join`, `to_set`), the cop raises at the node it
/// visits. Cop errors recorded from RuboCop 1.92.1 on the scenario projects (their offenses are
/// in expected.txt; since 1.92 a String Naming/MethodName `ForbiddenIdentifiers` is a substring
/// test, not an error).
#[test]
fn string_list_settings_raise_where_rubocop_does() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios");
    let cases: [(&str, &[&str]); 4] = [
        (
            "list_settings_string",
            &["Lint/MissingSuper cop was inspecting a.rb:21:2.", "Style/AsciiComments cop was inspecting a.rb."],
        ),
        (
            "list_settings_string_sweep",
            &[
                "Lint/UselessAccessModifier cop was inspecting a.rb:15:2.",
                "Lint/UselessAccessModifier cop was inspecting a.rb:30:0.",
                "Lint/UselessAccessModifier cop was inspecting a.rb:37:0.",
                "Lint/UselessAccessModifier cop was inspecting a.rb:4:0.",
                "Naming/ClassAndModuleCamelCase cop was inspecting a.rb:22:0.",
                "Naming/HeredocDelimiterNaming cop was inspecting a.rb:23:4.",
                "Style/ArgumentsForwarding cop was inspecting a.rb:27:0.",
                "Style/CommentAnnotation cop was inspecting a.rb.",
                "Style/GlobalVars cop was inspecting a.rb:33:0.",
                "Style/IfUnlessModifier cop was inspecting a.rb:41:0.",
                "Style/NumericLiterals cop was inspecting a.rb:33:7.",
                "Style/NumericLiterals cop was inspecting a.rb:34:4.",
                "Style/NumericLiterals cop was inspecting a.rb:35:4.",
                "Style/NumericLiterals cop was inspecting a.rb:39:10.",
            ],
        ),
        // `__LINE__` is an int node to RuboCop (#514).
        (
            "numeric_literals_source_line",
            &[
                "Style/NumericLiterals cop was inspecting a.rb:1:2.",
                "Style/NumericLiterals cop was inspecting a.rb:2:2.",
            ],
        ),
        // List settings set to `~` (#500): the merge removes the key, so a bare read is nil.
        (
            "list_settings_nil",
            &[
                "Layout/ClassStructure cop was inspecting a.rb:15:0.",
                "Layout/ClassStructure cop was inspecting a.rb:7:0.",
                "Layout/ClassStructure cop was inspecting app/controllers/posts_controller.rb:4:0.",
                "Layout/MultilineAssignmentLayout cop was inspecting a.rb:11:0.",
                "Layout/MultilineAssignmentLayout cop was inspecting a.rb:20:0.",
                "Layout/MultilineAssignmentLayout cop was inspecting a.rb:3:0.",
                "Layout/MultilineAssignmentLayout cop was inspecting a.rb:5:0.",
                "Lint/ConstantResolution cop was inspecting a.rb:15:6.",
                "Lint/ConstantResolution cop was inspecting a.rb:4:0.",
                "Lint/ConstantResolution cop was inspecting a.rb:5:4.",
                "Lint/ConstantResolution cop was inspecting a.rb:7:6.",
                "Lint/ConstantResolution cop was inspecting app/controllers/posts_controller.rb:4:24.",
                "Lint/ConstantResolution cop was inspecting app/controllers/posts_controller.rb:4:6.",
                "Naming/ClassAndModuleCamelCase cop was inspecting a.rb:7:0.",
                "Naming/MethodParameterName cop was inspecting a.rb:8:2.",
                "Naming/PredicatePrefix cop was inspecting a.rb:14:0.",
                "Naming/PredicatePrefix cop was inspecting a.rb:18:2.",
                "Naming/PredicatePrefix cop was inspecting a.rb:23:15.",
                "Naming/PredicatePrefix cop was inspecting a.rb:24:0.",
                "Rails/ActionOrder cop was inspecting app/controllers/posts_controller.rb:4:0.",
                "Style/BlockDelimiters cop was inspecting a.rb:10:0.",
                "Style/BlockDelimiters cop was inspecting a.rb:14:0.",
                "Style/BlockDelimiters cop was inspecting a.rb:20:4.",
                "Style/BlockDelimiters cop was inspecting a.rb:23:0.",
                "Style/CommentAnnotation cop was inspecting a.rb.",
                "Style/CommentAnnotation cop was inspecting app/controllers/posts_controller.rb.",
                "Style/Documentation cop was inspecting a.rb:7:0.",
                "Style/Documentation cop was inspecting app/controllers/posts_controller.rb:4:0.",
                "Style/FetchEnvVar cop was inspecting a.rb:4:0.",
                "Style/GlobalVars cop was inspecting a.rb:3:0.",
                "Style/SingleLineBlockParams cop was inspecting a.rb:10:0.",
                "Style/SingleLineBlockParams cop was inspecting a.rb:23:0.",
            ],
        ),
    ];
    for (name, want) in cases {
        let project = root.join(name).join("project");
        let out = rbcop(&project, &["-f", "e"]);
        let dir = format!("{}/", rbcop::config::ruby_path(&project.canonicalize().unwrap()));
        // Each error is printed as it happens and again in the summary.
        let mut errors: Vec<String> = text(&out.stderr)
            .lines()
            .filter_map(|l| l.strip_prefix("An error occurred while "))
            .map(|l| l.replace(&dir, ""))
            .collect();
        errors.sort();
        errors.dedup();
        assert_eq!(errors, want, "{name}");
    }
}

/// Below 3.3, whether the parser gem rejects a file where only the Lint/Syntax wording differs
/// (a documented gap), so the scenarios cannot record it: `foo (stmt ...)` with a second tNL or a
/// `;` after a newline before its `)` (#503), a leading `&.` on the line after `def recv` (#504).
/// Each row checked against RuboCop 1.91.0.
#[test]
fn legacy_lexer_newlines_reject_as_the_parser_gem() {
    let rows: &[(&str, &str, bool)] = &[
        ("3.2", "foo (a #c\n\n)\n", true),
        ("3.2", "foo (a\n#c\n\n)\n", true),
        ("2.6", "foo (a\n#c\n)\n", true),
        ("3.2", "foo (a\n#c\n)\n", false),
        ("3.2", "foo (a\n;)\n", true),
        ("3.2", "foo (a\n \n)\n", false),
        ("2.6", "foo (a\n \n)\n", true),
        ("3.2", "foo (a\n\\\n\n)\n", false),
        ("3.2", "foo (<<X\nb\n\nX\n)\n", false),
        ("3.2", "foo (<<X\nb\nX\n\n)\n", true),
        ("3.2", "def self\n&.foo; end\n", false),
        ("2.6", "def (x)\n&.foo; end\n", false),
        ("3.2", "def self # c\n&.foo; end\n", false),
        ("3.2", "def self\n# c\n&.foo; end\n", false),
        ("2.6", "def self\n# c\n&.foo; end\n", true),
        ("3.2", "def self\n\n&.foo; end\n", true),
    ];
    let dir = scratch("legacylexer");
    for &(target, src, rejects) in rows {
        let cfg = format!("AllCops:\n  NewCops: disable\n  SuggestExtensions: false\n  TargetRubyVersion: {target}\n");
        fs::write(dir.join(".rubocop.yml"), cfg).unwrap();
        fs::write(dir.join("t.rb"), src).unwrap();
        let out = text(&rbcop(&dir, &["--only", "Lint/Syntax", "-f", "e", "t.rb"]).stdout);
        assert_eq!(out.contains("Lint/Syntax"), rejects, "{target} {src:?}: {out}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// rubocop-rails' MigrationFileSkippable skips add_offense only (#535): an already-migrated file
/// still runs every cop, so its cop errors and directive warnings come out, but it gets no
/// offense and no correction.
#[test]
fn migrated_file_still_runs_cops() {
    let dir = scratch("migrated");
    let config = "plugins: [rubocop-rails]\nAllCops:\n  NewCops: disable\n  SuggestExtensions: false\n  \
                  MigratedSchemaVersion: \"20240101000000\"\nStyle/Documentation:\n  AllowedConstants: Foo, Bar\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    fs::create_dir_all(dir.join("db/migrate")).unwrap();
    let source = "# frozen_string_literal: true\n\nclass CreateX < ActiveRecord::Migration[7.0]\n  def change; end\nend\n\
                  puts 1 # rubocop:disable Debugger\nfoo \"a\"\n";
    let (old, new) = ("db/migrate/20200101000000_create_x.rb", "db/migrate/20250101000000_create_y.rb");
    for args in [&["-f", "e"][..], &["-f", "e", "-a"]] {
        fs::write(dir.join(old), source).unwrap();
        fs::write(dir.join(new), source).unwrap();
        let out = rbcop(&dir, args);
        let stderr = text(&out.stderr).replace(&format!("{}/", rbcop::config::ruby_path(&dir)), "");
        let printed: Vec<&str> = stderr.lines().take_while(|l| !l.is_empty()).collect();
        let warning = |f: &str| {
            format!(
                "{f}: Warning: no department given for Debugger. Run `rubocop -a --only Migration/DepartmentName` to fix."
            )
        };
        let error = |f: &str| format!("An error occurred while Style/Documentation cop was inspecting {f}:3:0.");
        for want in [warning(old), error(old), warning(new), error(new)] {
            assert!(printed.contains(&want.as_str()), "{args:?}: {stderr}");
        }
        let stdout = text(&out.stdout);
        assert!(!stdout.contains("20200101000000"), "{args:?}: {stdout}");
        assert!(stdout.contains("20250101000000"), "{args:?}: {stdout}");
        assert_eq!(fs::read_to_string(dir.join(old)).unwrap(), source);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A file's `no department given` warnings print when its CommentConfig is first analyzed (#545):
/// during the investigation when a cop reads it (any offense, Lint/MissingCopEnableDirective),
/// so before the cop errors; else after them, in Runner#check_for_redundant_disables?, which
/// --except Lint/RedundantCopDisableDirective skips. W = the warning, E = the cop error (RuboCop
/// 1.91.0).
#[test]
fn directive_warnings_print_when_comment_config_is_read() {
    let dir = scratch("warnorder");
    let config = "AllCops:\n  NewCops: disable\n  SuggestExtensions: false\nStyle/Documentation:\n  AllowedConstants: Foo, Bar\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    let source = "# frozen_string_literal: true\n\nclass X\n  def change; end\nend\nputs \"x\" # rubocop:disable StringLiterals\n";
    let rows: &[(&[&str], &str)] = &[
        (&[], "WE"),
        (&["--only", "Style/Documentation"], "EW"),
        (&["--only", "Style/Documentation", "--except", "Lint/RedundantCopDisableDirective"], "E"),
        (&["--only", "Style/Documentation,Style/StringLiterals"], "WE"),
        (&["--ignore-disable-comments", "--only", "Style/Documentation,Style/StringLiterals"], "EW"),
        (&["-a", "--only", "Style/Documentation,Migration/DepartmentName"], "WE"),
        (&["-a", "--ignore-disable-comments", "--only", "Style/Documentation,Style/StringLiterals"], "EW"),
    ];
    for &(args, want) in rows {
        fs::write(dir.join("t.rb"), source).unwrap();
        let args: Vec<&str> = ["-f", "e"].iter().chain(args).chain(&["t.rb"]).copied().collect();
        let stderr = text(&rbcop(&dir, &args).stderr);
        let got: String = stderr
            .lines()
            .take_while(|l| !l.is_empty())
            .filter_map(|l| {
                if l.starts_with("t.rb: Warning: no department given") {
                    Some('W')
                } else if l.starts_with("An error occurred while Style/Documentation") {
                    Some('E')
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(got, want, "{args:?}: {stderr}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// An empty `elsif b;end` (#636): Prism gives the elsif the `if`'s `then`; parser's range is
/// `elsif b;` for both offenses.
#[test]
fn empty_elsif_closed_by_semicolon_end_range() {
    let dir = scratch("elsif-semicolon");
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: disable\nStyle/MissingElse:\n  Enabled: true\n").unwrap();
    fs::write(dir.join("a.rb"), "if a then # c\nelsif b;end\n").unwrap();
    let out = rbcop(&dir, &["-f", "j", "--only", "Lint/EmptyConditionalBody,Style/MissingElse", "a.rb"]);
    let stdout = text(&out.stdout);
    let range = r#""start_line":2,"start_column":1,"last_line":2,"last_column":8,"length":8"#;
    assert_eq!(stdout.matches(range).count(), 2, "{stdout}");
    let _ = fs::remove_dir_all(&dir);
}

/// AmbiguousCopName (#633): Metrics/ParameterLists raises in on_def and again in on_args, so a
/// def over both limits has two cop errors (the def, the args).
#[test]
fn parameter_lists_raises_per_callback_under_ambiguous_cop_name() {
    let dir = scratch("ambiguous-parameter-lists");
    let config = "plugins: [rubocop-rails, rubocop-rspec]\nAllCops:\n  NewCops: enable\n  SuggestExtensions: false\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    let src = "# frozen_string_literal: true\n\n# rubocop:disable Output\ndef m(a, b, c, d, e, f, g = 1, h = 2, i = 3, j = 4); end\n";
    fs::write(dir.join("a.rb"), src).unwrap();
    let stderr = text(&rbcop(&dir, &["-f", "e", "a.rb"]).stderr);
    let mut errors: Vec<&str> =
        stderr.lines().filter(|l| l.starts_with("An error occurred while Metrics/ParameterLists")).collect();
    errors.sort_unstable();
    errors.dedup();
    assert!(errors.len() == 2 && errors[0].ends_with("a.rb:4:0.") && errors[1].ends_with("a.rb:4:5."), "{stderr}");
    let _ = fs::remove_dir_all(&dir);
}

/// A did-you-mean tie (Style/For and Style/Not are as similar to Style/Fooo) comes out as Ruby's
/// unstable `sort_by` orders the registry's names, in RuboCop's registration order (#612, #632).
#[test]
fn did_you_mean_tie_in_ruby_order() {
    let dir = scratch("did-you-mean-tie");
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nx = 1 # rubocop:disable Style/Fooo\np x\n").unwrap();
    for plugins in ["", "plugins: [rubocop-rspec]\n"] {
        fs::write(dir.join(".rubocop.yml"), format!("{plugins}AllCops:\n  SuggestExtensions: false\n")).unwrap();
        let out = rbcop(&dir, &["-f", "e", "a.rb"]);
        let stdout = text(&out.stdout);
        assert_eq!(stdout.matches("(did you mean `Style/For`?)").count(), 2, "{plugins}{stdout}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Plugin::Loader#normalize merges a Hash entry's value into the default plugin config: a value
/// that is no Hash raises TypeError before any plugin loads, so it wins over a later broken entry
/// (#619).
#[test]
fn plugin_hash_entry_value_must_be_a_hash() {
    let dir = scratch("plugin-entry-value");
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    for (entries, first) in [
        ("  - rubocop-performance:\n", "no implicit conversion of nil into Hash"),
        ("  - rubocop-performance: 1\n", "no implicit conversion of Integer into Hash"),
        ("  - rubocop-performance: []\n", "no implicit conversion of Array into Hash"),
        ("  - rubocop-rails:\n  - nonexistent-gem-xyz\n", "no implicit conversion of nil into Hash"),
    ] {
        fs::write(dir.join(".rubocop.yml"), format!("plugins:\n{entries}AllCops:\n  SuggestExtensions: false\n"))
            .unwrap();
        let out = rbcop(&dir, &["-f", "e", "a.rb"]);
        assert_eq!(out.status.code(), Some(2), "{entries}");
        assert_eq!(text(&out.stderr).lines().next().unwrap_or(""), first, "{entries}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// rubocop-internal_affairs' cops are enlisted, not registered: InternalAffairs comes after the
/// departments of the plugins the same config loads, so `Minitest/RedundantMessageArgument` stays
/// qualified and in the pending-cops notice (#626).
#[test]
fn internal_affairs_department_after_other_plugins() {
    let dir = scratch("internal-affairs-order");
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    for plugins in ["[rubocop-internal_affairs, rubocop-minitest]", "[rubocop-minitest, rubocop-internal_affairs]"] {
        fs::write(dir.join(".rubocop.yml"), format!("plugins: {plugins}\nAllCops:\n  SuggestExtensions: false\n"))
            .unwrap();
        let out = rbcop(&dir, &["-f", "e", "a.rb"]);
        assert!(text(&out.stderr).contains("\nMinitest/RedundantMessageArgument: # new in"), "{plugins}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A `plugin_class_name` naming another plugin's class integrates that plugin's rules: the entry
/// gem's cops are registered but unconfigured, so they all run (#627).
#[test]
fn plugin_class_name_of_another_plugin_brings_its_rules() {
    let dir = scratch("plugin-class-other");
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\ny = 'a'.downcase == 'b'\np y\n").unwrap();
    fs::write(
        dir.join(".rubocop.yml"),
        "plugins:\n  - rubocop-rails\n  - rubocop-performance:\n      plugin_class_name: RuboCop::Rails::Plugin\nAllCops:\n  SuggestExtensions: false\n  NewCops: enable\n",
    )
    .unwrap();
    let out = rbcop(&dir, &["-f", "e", "a.rb"]);
    assert!(text(&out.stdout).contains("Performance/Casecmp"), "{}", text(&out.stdout));
    let _ = fs::remove_dir_all(&dir);
}

/// rubocop-rails reads config/database.yml with YAML.unsafe_load_file: a class Ruby cannot resolve
/// raises in the cop, at every node that asks for the database (#629).
#[test]
fn database_yml_unresolvable_class_raises_in_cop() {
    let dir = scratch("database-yml-class");
    fs::create_dir_all(dir.join("config")).unwrap();
    fs::create_dir_all(dir.join("db/migrate")).unwrap();
    fs::write(dir.join(".rubocop.yml"), "plugins:\n  - rubocop-rails\nAllCops:\n  NewCops: enable\n  SuggestExtensions: false\n  TargetRailsVersion: 7.0\n").unwrap();
    let file = "db/migrate/20200101000000_add_users.rb";
    fs::write(
        dir.join(file),
        "class AddUsers < ActiveRecord::Migration[7.0]\n  def change\n    add_column :users, :name, :string\n    add_column :users, :age, :integer\n  end\nend\n",
    )
    .unwrap();
    for (x, errors) in [("!ruby/object:Foo {}", 4), ("!ruby/object:Date {}", 0), ("!ruby/class Foo", 4)] {
        fs::write(dir.join("config/database.yml"), format!("development:\n  adapter: postgresql\n  x: {x}\n")).unwrap();
        let out = rbcop(&dir, &["-f", "e", "--only", "Rails/BulkChangeTable", file]);
        let printed = text(&out.stderr)
            .lines()
            .take_while(|l| !l.is_empty())
            .filter(|l| l.starts_with("An error occurred"))
            .count();
        assert_eq!(printed, errors, "{x}");
        assert_eq!(text(&out.stdout).contains("BulkChangeTable"), errors == 0, "{x}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// An RSpec/LeakyLocalVariable raise (a nil Language list) ends RuboCop's VariableForce walk for
/// every joining cop: their offenses from scopes left later are lost (#631).
#[test]
fn leaky_local_variable_error_cuts_the_force_walk() {
    let dir = scratch("force-walk-cut");
    fs::write(
        dir.join(".rubocop.yml"),
        "plugins: [rubocop-rspec]\nAllCops:\n  DisabledByDefault: true\n  SuggestExtensions: false\nRSpec:\n  Include: [\"**/*.rb\"]\n  Language:\n    Hooks:\nLint/UselessAssignment:\n  Enabled: true\nLint/UnusedBlockArgument:\n  Enabled: true\nRSpec/LeakyLocalVariable:\n  Enabled: true\n",
    )
    .unwrap();
    fs::write(dir.join("c.rb"), "describe Foo do\n  before do\n    x = 1\n  end\n  [1].each { |a| 1 }\nend\n").unwrap();
    let out = rbcop(&dir, &["-f", "e", "c.rb"]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains("Lint/UselessAssignment"), "{stdout}");
    assert!(!stdout.contains("Lint/UnusedBlockArgument"), "{stdout}");
    assert!(text(&out.stderr).contains("An error occurred while RSpec/LeakyLocalVariable cop was inspecting"));
    let _ = fs::remove_dir_all(&dir);
}

/// SARIF's artifact URI turns backslashes into slashes on every platform
/// (`PathUtil.smart_path(file).tr('\\', '/')`): on Unix a backslash is part of the file name.
#[cfg(unix)] // a backslash in a file name
#[test]
fn sarif_uri_turns_backslashes() {
    let dir = scratch("sarif-backslash");
    fs::write(dir.join("a\\b.rb"), "binding.pry\n").unwrap();
    let out = rbcop(&dir, &["--only", "Lint/Debugger", "-f", "sarif", "a\\b.rb"]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains(r#""artifactLocation":{"uri":"a/b.rb"}"#), "{stdout}");
    let _ = fs::remove_dir_all(&dir);
}

/// Deliberate difference: Lint/ScriptPermission's chmod stays inside the project, as a corrected source does.
#[cfg(unix)] // symlinks, Unix modes or euid
#[test]
fn autocorrect_changes_no_mode_outside_project() {
    let (dir, outside) = (scratch("mode"), scratch("mode-outside"));
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let files = [dir.join("in.rb"), outside.join("out.rb")];
    for f in &files {
        fs::write(f, "#!/usr/bin/env ruby\n").unwrap();
        fs::set_permissions(f, fs::Permissions::from_mode(0o644)).unwrap();
    }
    symlink(&files[1], dir.join("link.rb")).unwrap();
    let run = |cwd: &Path, args: &[&str]| {
        let out = rbcop(cwd, &[&["-A", "--only", "Lint/ScriptPermission", "--format", "emacs"], args].concat());
        assert!(text(&out.stderr).is_empty(), "{}", text(&out.stderr));
        text(&out.stdout)
    };
    let out = run(&dir, &[]);
    assert!(out.contains("Script file link.rb doesn't have execute permission."), "{out}");
    assert_eq!(files.each_ref().map(|f| mode(f)), [0o755, 0o644]);
    // A file named on the command line is part of the project.
    let named = files[1].to_str().unwrap();
    run(&dir, &[named]);
    assert_eq!(mode(&files[1]), 0o755);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

/// Lint/ScriptPermission looks at no file for a source from stdin, however the option is written, and
/// `--diff` changes no mode (a deliberate difference: RuboCop's does).
#[cfg(unix)] // Unix modes
#[test]
fn stdin_and_diff_make_nothing_executable() {
    let dir = scratch("mode-stdin");
    let file = dir.join("a.rb");
    let source = "#!/usr/bin/env ruby\n";
    fs::write(&file, source).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    for args in [&["-A", "-sa.rb"][..], &["-A", "--stdi", "a.rb"], &["-A", "--stdin=a.rb"], &["-A", "--diff"]] {
        let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
            .args(["--only", "Lint/ScriptPermission", "--cache", "false"])
            .args(args)
            .current_dir(&dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // --diff reads no stdin and may be gone already.
        let _ = std::io::Write::write_all(&mut child.stdin.take().unwrap(), source.as_bytes());
        let out = child.wait_with_output().unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o644, "{args:?}");
        let reported = text(&out.stdout).contains("doesn't have execute permission");
        assert!(!reported || args.contains(&"--diff"), "{args:?}: {}", text(&out.stdout));
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A required Ruby file nested deeper than rbcop inspects is not searched for cops.
#[test]
fn a_deeply_nested_required_file_does_not_overflow_the_stack() {
    let dir = scratch("deep-require");
    // `default_configuration =`: read a second time, for the defaults it injects.
    let chain = ".a".repeat(300_000);
    fs::write(dir.join("deep.rb"), format!("default_configuration = 1\nx{chain}\n")).unwrap();
    fs::write(dir.join(".rubocop.yml"), "require: ./deep.rb\nAllCops:\n  NewCops: disable\n").unwrap();
    fs::write(dir.join("a.rb"), "binding.pry\n").unwrap();
    let out = rbcop(&dir, &["--only", "Lint/Debugger", "-f", "emacs", "a.rb"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    let _ = fs::remove_dir_all(&dir);
}

/// `-v` and `-V` print RuboCop's versions, so rbcop's own needs an option; a broken config does not stop it.
#[test]
fn rbcop_version_names_the_build() {
    let dir = scratch("rbcop-version");
    fs::write(dir.join(".rubocop.yml"), "[").unwrap();
    let out = rbcop(&dir, &["--rbcop-version"]);
    let want = format!("rbcop {} (RuboCop {})\n", env!("CARGO_PKG_VERSION"), rbcop::config::RUBOCOP_VERSION);
    assert_eq!((text(&out.stdout), text(&out.stderr), out.status.code()), (want, String::new(), Some(0)));
    let _ = fs::remove_dir_all(&dir);
}
