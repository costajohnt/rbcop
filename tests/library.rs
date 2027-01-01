//! The library API (src/api.rs): what it finds and corrects is what the command line does, and one
//! config changes nothing in another.

mod common;

use rbcop::{Config, Mode, Report, autocorrect, lint};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbcop-library-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // Without the `\\?\` Windows adds.
    PathBuf::from(rbcop::config::ruby_path(&dir.canonicalize().unwrap()))
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let to = to.join(e.file_name());
        // Symlinked directories (a loop in one scenario) are left out.
        match e.file_type().unwrap() {
            t if t.is_dir() => copy(&e.path(), &to),
            _ if e.path().is_file() => drop(fs::copy(e.path(), to).unwrap()),
            _ => {}
        }
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn cli(config: &Path, args: &[&str], dir: &Path) -> Output {
    common::command(env!("CARGO_BIN_EXE_rbcop"))
        // As the library runs in this process.
        .env_remove("RBCOP_TEST_LF")
        .env_remove("RBCOP_TEST_KEEP_BROKEN")
        .args(["--no-ruby", "--cache", "false", "--display-cop-names", "--format", "emacs", "-c"])
        .arg(config)
        .args(args)
        .arg(dir)
        .output()
        .unwrap()
}

/// `report` as `-f emacs` prints it.
fn emacs(path: &Path, report: &Report) -> Vec<String> {
    rbcop::formatter::offenses(&report.text, &report.offenses, |o| format!("{}: {}", o.cop, o.message))
        .iter()
        .map(|o| {
            let tag = match o.status {
                s if s.corrected() => "[Corrected] ",
                s if s.correctable() => "[Correctable] ",
                _ => "",
            };
            let message = o.message.replace('\n', " ");
            format!(
                "{}:{}:{}: {}: {tag}{message}",
                rbcop::config::ruby_path(path),
                o.line,
                o.real_column(),
                o.severity.code()
            )
        })
        .collect()
}

fn sorted(mut lines: Vec<String>) -> Vec<String> {
    lines.sort();
    lines
}

/// `bytes` as the command line leaves them in a file: on Windows with CRLF line ends. Each byte goes
/// through the character of its number, as they need not be UTF-8.
fn on_disk(bytes: &[u8]) -> Vec<u8> {
    let text: String = bytes.iter().map(|&b| char::from(b)).collect();
    rbcop::autocorrect::as_written(&text).chars().map(|c| c as u8).collect()
}

/// The library and `rbcop -c` on the project in `dir`, linting and then correcting it. Whether
/// there was anything to compare: a run the command line ends with an error is one the library
/// reports too.
fn compare(dir: &Path) -> Result<bool, String> {
    let path = dir.join(".rubocop.yml");
    let yaml = fs::read_to_string(&path).unwrap();
    let listed = cli(&path, &["-L"], dir);
    let expected = cli(&path, &[], dir);
    let config = match Config::from_yaml(&yaml, &path) {
        Ok(config) => config,
        // The command line runs without the plugin it may not look for, and with `-c` it accepts a
        // Ruby version it refuses in a config it finds itself.
        Err(e) if e.contains("needs Ruby") || e.contains("Ruby version") => return Ok(false),
        Err(_) if expected.status.code() == Some(2) => return Ok(true),
        Err(e) => return Err(format!("from_yaml: {e}\n{}", text(&expected.stdout))),
    };
    let cwd = std::env::current_dir().unwrap();
    let files: Vec<PathBuf> = text(&listed.stdout).lines().map(|l| cwd.join(l)).collect();
    let (mut found, mut fixed, mut errors) = (Vec::new(), Vec::new(), Vec::new());
    let mut sources = Vec::new();
    for file in &files {
        let path = rbcop::config::expand_path(file, &cwd);
        let bytes = fs::read(&path).unwrap();
        let report = lint(&bytes, &path, &config);
        found.extend(emacs(&path, &report));
        errors.extend(report.errors);
        let f = autocorrect(&bytes, &path, &config, Mode::All);
        fixed.extend(emacs(&path, &f.report));
        errors.extend(f.report.errors.iter().cloned());
        sources.push((path, f.bytes().map_or(bytes, |b| on_disk(&b))));
    }
    let check = |what: &str, out: &Output, mut found: Vec<String>| {
        let mut expected = sorted(text(&out.stdout).lines().map(String::from).collect());
        if what == "autocorrect" {
            // Corrected by a chmod, so gone after the command line's first pass.
            for lines in [&mut expected, &mut found] {
                lines.retain(|l| !l.contains(" Lint/ScriptPermission: "));
            }
        }
        match (found == expected, out.status.code()) {
            (true, _) => Ok(()),
            (false, Some(2)) if !errors.is_empty() => Ok(()),
            _ => {
                let only = |mark: &str, a: &[String], b: &[String]| -> String {
                    a.iter().filter(|l| !b.contains(l)).map(|l| format!("\n{mark} {l}")).collect()
                };
                let (missed, extra) = (only("-", &expected, &found), only("+", &found, &expected));
                Err(format!("{what}:{missed}{extra}\n{errors:?}\n{}", text(&out.stderr)))
            }
        }
    };
    check("lint", &expected, sorted(found))?;
    let corrected = cli(&path, &["-A"], dir);
    check("autocorrect", &corrected, sorted(fixed))?;
    if corrected.status.code() != Some(2) {
        for (path, source) in sources {
            let written = fs::read(&path).unwrap();
            if written != source {
                // Escaped: read as UTF-8, bytes that are not would all look the same (#1005).
                let [cli, library] = [&written, &source].map(|b| b.escape_ascii().to_string().replace("\\n", "\n"));
                return Err(format!("{}:\ncommand line:\n{cli}\n--- library:\n{library}", path.display()));
            }
        }
    }
    Ok(true)
}

/// tests/fixtures, and every config scenario (tests/scenarios) the library can run: the project
/// index is the command line's, and it prints two settings' extra text in its messages. All in
/// one process, on several threads, so this is also what shows that the configs stay apart.
#[test]
fn finds_and_corrects_what_the_command_line_does() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let tmp = scratch("cli");
    let mut projects = vec![(tests.join("fixtures"), "AllCops:\n  NewCops: enable\n".to_string())];
    let mut scenarios: Vec<PathBuf> =
        fs::read_dir(tests.join("scenarios")).unwrap().map(|e| e.unwrap().path()).collect();
    scenarios.sort();
    for dir in scenarios {
        // `-A` does not end on these, in the command line either: a heredoc whose terminator line
        // holds a control character grows with every pass.
        if ["heredoc_nul", "heredoc_control"].iter().any(|n| dir.to_string_lossy().contains(n)) {
            continue;
        }
        let project = dir.join("project");
        let Ok(yaml) = fs::read_to_string(project.join(".rubocop.yml")) else { continue };
        if !["UseProjectIndex", "ExtraDetails", "DisplayStyleGuide"].iter().any(|k| yaml.contains(k)) {
            projects.push((project, yaml));
        }
    }
    let (next, compared) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let failures = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                while let Some((i, (project, yaml))) =
                    Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, projects.get(i)?)))
                {
                    let dir = tmp.join(i.to_string());
                    copy(project, &dir);
                    fs::write(dir.join(".rubocop.yml"), yaml).unwrap();
                    match compare(&dir) {
                        Ok(yes) => drop(compared.fetch_add(usize::from(yes), Ordering::Relaxed)),
                        Err(e) => failures.lock().unwrap().push(format!("{}: {e}", project.display())),
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} projects differ:\n{}", failures.len(), failures.join("\n\n"));
    let compared = compared.into_inner();
    assert!(compared > 250, "only {compared} of {} projects were compared", projects.len());
    let _ = fs::remove_dir_all(&tmp);
}

fn cops(report: &Report) -> Vec<&str> {
    report.offenses.iter().map(|o| o.cop).collect()
}

/// A config's plugins, and the cops a file it `require:`s replaces, are its own, whichever of two
/// configs loads first.
#[test]
fn configs_do_not_affect_each_other() {
    let dir = scratch("configs");
    fs::write(dir.join("patch.rb"), "class RuboCop::Cop::Style::NilComparison\n  MSG = 'no'\nend\n").unwrap();
    let only = "AllCops:\n  DisabledByDefault: true\nStyle/NilComparison:\n  Enabled: true\n";
    let source = b"User.find_by_id(1)\nx == nil # rubocop:disable Rails/Output\n";
    let fix = |yaml: &str| Config::from_yaml(yaml, &dir.join(".rubocop.yml")).unwrap();
    let plain = || fix(&format!("{only}Lint/CopDirectiveSyntax:\n  Enabled: true\n"));
    let rails =
        || fix(&format!("plugins:\n  - rubocop-rails\n{only}Rails/DynamicFindBy:\n  Enabled: true\n  Whitelist: []\n"));
    let patched = || fix(&format!("require:\n  - ./patch.rb\n{only}"));

    let check_plain = |c: &Config| {
        // rubocop-rails is not loaded here, so the directive names a cop nothing knows.
        assert_eq!(cops(&lint(source, &dir.join("a.rb"), c)), ["Style/NilComparison", "Lint/CopDirectiveSyntax"]);
        let fixed = autocorrect(source, &dir.join("a.rb"), c, Mode::All).source.unwrap();
        assert_eq!(fixed, "User.find_by_id(1)\nx.nil? # rubocop:disable Rails/Output\n");
    };
    let check_rails = |c: &Config| {
        assert_eq!(cops(&lint(source, &dir.join("a.rb"), c)), ["Rails/DynamicFindBy", "Style/NilComparison"]);
        let fixed = autocorrect(source, &dir.join("a.rb"), c, Mode::All).source.unwrap();
        assert_eq!(fixed, "User.find_by(id: 1)\nx.nil? # rubocop:disable Rails/Output\n");
    };
    let check_patched = |c: &Config| {
        assert_eq!(cops(&lint(source, &dir.join("a.rb"), c)), [""; 0]);
        assert_eq!(autocorrect(source, &dir.join("a.rb"), c, Mode::All).source, None);
    };

    let (p, r, l) = (plain(), rails(), patched());
    check_plain(&p);
    check_rails(&r);
    check_patched(&l);
    check_rails(&r);
    check_plain(&p);
    let (l, r, p) = (patched(), rails(), plain());
    check_patched(&l);
    check_rails(&r);
    check_plain(&p);
    let _ = fs::remove_dir_all(&dir);
}

/// What needs Ruby is an error, and loading a config prints nothing. In a process of its own,
/// whose PATH holds only stand-ins that leave a file when started.
#[cfg(unix)]
#[test]
fn configs_start_no_process_and_print_nothing() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "RBCOP_LIBRARY_TEST_DIR";
    const NEED_RUBY: [&str; 4] = [
        "AllCops:\n  NewCops: <%= 'enable' %>\n",
        "inherit_gem:\n  some-gem: config.yml\n",
        "inherit_from: https://example.invalid/rubocop.yml\n",
        "plugins:\n  - rubocop-fake\n",
    ];
    if let Some(dir) = std::env::var_os(CHILD) {
        let path = Path::new(&dir).join(".rubocop.yml");
        for yaml in NEED_RUBY {
            let e = Config::from_yaml(yaml, &path).err().unwrap_or_else(|| panic!("no error: {yaml}"));
            assert!(e.contains("needs Ruby"), "{e}");
        }
        let c = Config::from_yaml("Style/Alias:\n  Nonsense: 1\nrequire:\n  - ./patch.rb\n", &path).unwrap();
        assert!(c.warnings()[0].contains("Style/Alias does not support Nonsense parameter"), "{:?}", c.warnings());
        assert!(c.warnings()[1].ends_with("cops in the Ruby files it requires are not run"), "{:?}", c.warnings());
        lint(b"x == nil\n", &Path::new(&dir).join("a.rb"), &c);
        return;
    }
    let dir = scratch("no-process");
    let bin = dir.join("bin");
    fs::create_dir(&bin).unwrap();
    for exe in ["ruby", "rubocop", "bundle", "git"] {
        fs::write(bin.join(exe), format!("#!/bin/sh\n: > \"${{0%/*}}/../ran-{exe}\"\nexit 1\n")).unwrap();
        fs::set_permissions(bin.join(exe), fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(dir.join("patch.rb"), "class RuboCop::Cop::Style::NilComparison\nend\n").unwrap();
    fs::write(dir.join("a.rb"), "x = 1\n").unwrap();
    let ran = || fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("ran-"));
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "configs_start_no_process_and_print_nothing", "--nocapture"])
        .env("PATH", &bin)
        .env(CHILD, &dir)
        .output()
        .unwrap();
    assert!(child.status.success(), "{}{}", text(&child.stdout), text(&child.stderr));
    assert!(text(&child.stdout).contains("1 passed"), "{}", text(&child.stdout));
    assert_eq!(text(&child.stderr), "");
    assert!(!ran());
    // The command line does start Ruby for each of them, so the stand-ins would have shown it.
    for yaml in NEED_RUBY {
        fs::write(dir.join(".rubocop.yml"), yaml).unwrap();
        common::command(env!("CARGO_BIN_EXE_rbcop")).arg("a.rb").current_dir(&dir).env("PATH", &bin).output().unwrap();
        assert!(dir.join("ran-ruby").exists(), "{yaml}");
        fs::remove_file(dir.join("ran-ruby")).unwrap();
    }
    let _ = fs::remove_dir_all(&dir);
}

/// The text is the config: nothing need be at the path, and what is there is not read. What it
/// inherits from is.
#[test]
fn from_yaml_takes_the_text() {
    let dir = scratch("from-yaml");
    let path = dir.join("sub/.rubocop.yml");
    let yaml = "inherit_from: ../base.yml\nAllCops:\n  DisabledByDefault: true\n  Exclude:\n    - gen/**/*\n";
    fs::write(dir.join("base.yml"), "Style/NilComparison:\n  Enabled: true\n").unwrap();
    let check = |c: &Config| {
        assert_eq!(cops(&lint(b"x == nil\n", &dir.join("sub/a.rb"), c)), ["Style/NilComparison"]);
        assert!(c.excludes(&dir.join("sub/gen/a.rb")));
        assert!(!c.excludes(&dir.join("sub/a.rb")));
        assert!(c.warnings().is_empty(), "{:?}", c.warnings());
    };
    check(&Config::from_yaml(yaml, &path).unwrap());
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(&path, "Not: [valid\n").unwrap();
    check(&Config::from_yaml(yaml, &path).unwrap());
    let error = |c: Result<Config, String>| c.err().unwrap();
    assert!(error(Config::from_file(&path)).contains(&rbcop::config::ruby_path(&path)));
    fs::write(&path, yaml).unwrap();
    check(&Config::from_file(&path).unwrap());
    assert!(error(Config::from_file(&dir.join("none.yml"))).starts_with("Configuration file not found: "));
    assert!(error(Config::from_yaml("Style/Nope:\n  Enabled: true\n", &path)).starts_with("unrecognized cop"));
    assert!(
        error(Config::from_yaml("AllCops:\n  TargetRubyVersion: 9.9\n", &path)).contains("unknown Ruby version 9.9")
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Offsets are into `Report::text`, not the bytes given: CRLF and other encodings move them.
#[test]
fn offsets_index_the_report_text() {
    let yaml = "AllCops:\n  DisabledByDefault: true\nLayout/TrailingWhitespace:\n  Enabled: true\n";
    let config = Config::from_yaml(yaml, Path::new("/app/.rubocop.yml")).unwrap();
    for source in [
        &b"a = 1\r\nb = 2\r\nc = 3 \t\r\n"[..],
        b"# encoding: iso-8859-1\na = '\xe9\xe8'\nb = 3 \t\n",
        "a = 'é'\nb = 3 \t\n".as_bytes(),
    ] {
        let report = lint(source, Path::new("/app/a.rb"), &config);
        let [o] = &report.offenses[..] else { panic!("{report:?}") };
        assert_eq!(&report.text[o.start..o.end], " \t");
        assert!(!report.text.contains('\r'));
    }
    let fixed = autocorrect(b"a = 1\r\nb = 2 \t\r\n", Path::new("/app/a.rb"), &config, Mode::Safe);
    let source = fixed.source.unwrap();
    assert_eq!(source.replace("\r\n", "\n"), "a = 1\nb = 2\n");
    let [o] = &fixed.report.offenses[..] else { panic!("{:?}", fixed.report) };
    assert!(o.corrected);
    assert_eq!(&o.source.as_ref().unwrap()[o.start..o.end], " \t");
}

/// `Fixed::bytes` has the bytes RuboCop 1.93.0 writes, recorded in tests/autocorrect (#1005).
#[test]
fn corrected_bytes_are_what_rubocop_writes() {
    let case = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/autocorrect/binary_invalid_bytes");
    let config = Config::from_file(&case.join("config.yml")).unwrap();
    let mut raw = 0;
    for e in fs::read_dir(case.join("input")).unwrap().flatten() {
        let (path, name) = (e.path(), e.file_name());
        let input = fs::read(&path).unwrap();
        let fixed = autocorrect(&input, &path, &config, Mode::All);
        let expected = fs::read(case.join("expected").join(&name)).unwrap();
        raw += usize::from(expected != input && std::str::from_utf8(&expected).is_err());
        assert_eq!(fixed.bytes().is_some(), expected != input, "{name:?}");
        let bytes = fixed.bytes().unwrap_or(input);
        assert_eq!(bytes.escape_ascii().to_string(), expected.escape_ascii().to_string(), "{name:?}");
    }
    assert!(raw >= 10, "only {raw} corrected files have bytes that are not UTF-8");
}

/// Lint/ScriptPermission's correction is a chmod, which a buffer does not ask for.
#[cfg(unix)]
#[test]
fn autocorrect_changes_no_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("chmod");
    let file = dir.join("script.rb");
    let source = "#!/usr/bin/env ruby\n";
    fs::write(&file, source).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let mode = || fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    let yaml = "AllCops:\n  DisabledByDefault: true\nLint/ScriptPermission:\n  Enabled: true\n";
    let config = Config::from_yaml(yaml, &dir.join(".rubocop.yml")).unwrap();
    let fixed = autocorrect(source.as_bytes(), &file, &config, Mode::All);
    assert_eq!((cops(&fixed.report), fixed.source, mode()), (vec!["Lint/ScriptPermission"], None, 0o644));
    // The command line's does.
    fs::write(dir.join(".rubocop.yml"), yaml).unwrap();
    cli(&dir.join(".rubocop.yml"), &["-A"], &dir);
    assert_eq!(mode(), 0o755);
    let _ = fs::remove_dir_all(&dir);
}

/// Ruby nested at the limit and past it, from a thread whose stack holds neither.
#[test]
fn deep_nesting_does_not_overflow_the_callers_stack() {
    let dir = scratch("deep");
    let yaml = "AllCops:\n  NewCops: enable\n";
    let path = dir.join(".rubocop.yml");
    fs::write(&path, yaml).unwrap();
    let config = Config::from_yaml(yaml, &path).unwrap();
    for depth in [990, 5000] {
        let file = dir.join(format!("deep_{depth}.rb"));
        let source = format!("x = {}1{}\n", "[".repeat(depth), "]".repeat(depth));
        fs::write(&file, &source).unwrap();
        let (report, fixed) = std::thread::scope(|s| {
            let call =
                || (lint(source.as_bytes(), &file, &config), autocorrect(source.as_bytes(), &file, &config, Mode::All));
            std::thread::Builder::new().stack_size(512 << 10).spawn_scoped(s, call).unwrap().join().unwrap()
        });
        for (args, report) in [(&[][..], &report), (&["-A"][..], &fixed.report)] {
            let out = cli(&path, args, &file);
            assert_eq!(sorted(text(&out.stdout).lines().map(String::from).collect()), sorted(emacs(&file, report)));
            assert_eq!(report.errors.is_empty(), depth == 990, "{:?}", report.errors);
            assert!(report.errors.iter().all(|e| text(&out.stderr).contains(e)), "{:?}", report.errors);
        }
        assert_eq!(
            fixed.source.map_or(source, |s| rbcop::autocorrect::as_written(&s).into_owned()),
            fs::read_to_string(&file).unwrap()
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

/// One config on several threads at once, each file as on one thread.
#[test]
fn threads_share_a_config() {
    let config = Config::from_yaml("plugins:\n  - rubocop-rails\n", Path::new("/app/.rubocop.yml")).unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/autocorrect");
    let files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter_map(|e| fs::read_dir(e.path().join("input")).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "rb")))
        .take(60)
        .collect();
    assert_eq!(files.len(), 60);
    let run = || -> Vec<String> {
        files
            .iter()
            .map(|f| {
                let source = fs::read(f).unwrap();
                let fixed = autocorrect(&source, f, &config.clone(), Mode::All);
                format!("{:?}\n{fixed:?}", lint(&source, f, &config))
            })
            .collect()
    };
    let expected = run();
    std::thread::scope(|s| {
        for t in (0..8).map(|_| s.spawn(run)).collect::<Vec<_>>() {
            assert!(t.join().unwrap() == expected);
        }
    });
}

fn edits_of(config: &Config) -> Vec<Option<Vec<(usize, usize, String)>>> {
    let report = lint(b"x = [1,2]\n", Path::new("/app/a.rb"), config);
    let found: Vec<_> = report.offenses.into_iter().filter(|o| o.cop == "Layout/SpaceAfterComma").collect();
    assert_eq!(found.len(), 1);
    found.into_iter().map(|o| o.edits).collect()
}

#[test]
fn edits_are_recorded_only_for_the_config_that_asks() {
    let yaml = "AllCops:\n  DisabledByDefault: true\nLayout/SpaceAfterComma:\n  Enabled: true\n";
    let config = Config::from_yaml(yaml, Path::new("/app/.rubocop.yml")).unwrap();
    let recording = config.record_edits(true);
    assert_eq!(edits_of(&config), [None]);
    assert_eq!(edits_of(&recording), [Some(vec![(6, 7, ", ".to_string())])]);
    assert_eq!(edits_of(&config), [None], "recording is not process-wide");
    assert_eq!(edits_of(&recording.record_edits(false)), [None]);
}

#[test]
fn autocorrect_mode_says_which_flag_corrects_a_cop() {
    let config =
        Config::from_yaml("Layout/TrailingWhitespace:\n  AutoCorrect: false\n", Path::new("/app/.rubocop.yml"))
            .unwrap();
    assert_eq!(config.autocorrect_mode("Layout/SpaceAfterComma"), Some(Mode::Safe));
    assert_eq!(config.autocorrect_mode("Lint/BooleanSymbol"), Some(Mode::All), "SafeAutoCorrect: false");
    assert_eq!(config.autocorrect_mode("Layout/TrailingWhitespace"), None, "AutoCorrect: false");
    assert_eq!(config.autocorrect_mode("Metrics/MethodLength"), None, "no correction");
    assert_eq!(config.autocorrect_mode("Made/Up"), None, "not implemented");
}

#[test]
fn cops_lists_what_rbcop_implements() {
    let all = rbcop::cops();
    let find = |name: &str| all.iter().find(|c| c.name == name).map(|c| c.supports_autocorrect);
    assert_eq!(find("Layout/SpaceAfterComma"), Some(true));
    assert_eq!(find("Metrics/MethodLength"), Some(false));
    assert_eq!(find("Made/Up"), None);
    let mut names: Vec<_> = all.iter().map(|c| c.name).collect();
    names.dedup();
    assert_eq!(names.len(), all.len(), "each cop once");
}

#[test]
fn directive_warnings_are_in_the_report_of_their_file_only() {
    let config = Config::from_yaml("AllCops:\n  NewCops: disable\n", Path::new("/app/.rubocop.yml")).unwrap();
    let path = Path::new("/app/a.rb");
    let warned = lint(b"# rubocop:disable LineLength\nx = 1\n", path, &config);
    assert_eq!(
        warned.warnings,
        [format!(
            "{}: Warning: no department given for LineLength. Run `rubocop -a --only Migration/DepartmentName` to fix.",
            rbcop::config::ruby_path(&rbcop::config::expand_path(path, &std::env::current_dir().unwrap()))
        )]
    );
    assert!(warned.errors.is_empty(), "{:?}", warned.errors);
    // Nothing carries over to the next file linted on this thread.
    assert!(lint(b"x = 1\n", path, &config).warnings.is_empty());
    let fixed = autocorrect(b"# rubocop:disable LineLength\nx = 1\n", path, &config, Mode::Safe);
    assert_eq!(fixed.report.warnings.len(), 1, "{:?}", fixed.report.warnings);
}
