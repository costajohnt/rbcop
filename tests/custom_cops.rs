//! A project's own cops through `rbcop::register` and `rbcop::cli::main` (docs/custom-cops.md):
//! examples/custom_cops.rs, the binary of a project whose plugin is `rubocop-acme`, treats them as
//! RuboCop treats a plugin gem's, and starts no Ruby for them.

mod common;
#[allow(dead_code)] // its main
#[path = "../examples/custom_cops.rs"]
mod example;

use rbcop::prelude::*;
use rbcop::testing::CopTest;
use rbcop::{Config, Plugin, Registered, register};
use std::fs;
use std::path::{Path, PathBuf};

const SLEEPY: &str = "# frozen_string_literal: true\n\nsleep 1\n";

/// The example's binary, which `cargo test` builds next to the test's own directory. With
/// `--test custom_cops` it does not: run `cargo build --release --example custom_cops` before.
fn program() -> PathBuf {
    let deps = std::env::current_exe().unwrap();
    let name = format!("custom_cops{}", std::env::consts::EXE_SUFFIX);
    deps.parent().unwrap().parent().unwrap().join("examples").join(name)
}

/// A project with `config` and `files`, whose PATH has a stand-in `ruby`, `rubocop` and `bundle`
/// that leave their arguments in `ran`.
fn project(name: &str, config: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbcop-custom-cops-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in files.iter().chain(&[(".rubocop.yml", config)]) {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::create_dir_all(dir.join("bin")).unwrap();
    #[cfg(unix)]
    for exe in ["ruby", "rubocop", "bundle"] {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("bin").join(exe);
        fs::write(&path, "#!/bin/sh\necho \"$@\" > \"${0%/*}/../ran\"\nexit 1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

/// Exit status, stdout and stderr, with the fallback as it is by default.
fn run(program: &Path, dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = common::command(program)
        .env_remove("RBCOP_FALLBACK")
        .env("PATH", dir.join("bin"))
        .args(["--cache", "false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code().unwrap(), text(&out.stdout), text(&out.stderr))
}

fn emacs(dir: &Path, args: &[&str]) -> (i32, Vec<String>) {
    let (status, out, err) = run(&program(), dir, &[&["--format", "emacs"], args].concat());
    assert_eq!(err, "", "{out}");
    let name = |l: &str| l.rsplit_once(".rb:").map(|(p, l)| format!("{}:{l}", p.rsplit(['/', '\\']).next().unwrap()));
    (status, out.lines().filter_map(name).collect())
}

const ACME_ONLY: &str = "plugins: rubocop-acme\nAllCops:\n  DisabledByDefault: true\nAcme:\n  Enabled: true\n";

#[test]
fn cops_run_with_their_default_config_and_no_ruby() {
    let long = "# a\n# b\n# c\n# d\n";
    let dir = project("run", ACME_ONLY, &[("test/a.rb", SLEEPY), ("lib/b.rb", SLEEPY), ("lib/c.rb", long)]);
    let found = vec![
        // on_file; lib/b.rb is not in Acme/NoSleep's Include.
        "c:1:1: C: Acme/CommentLength: Comment has 4 lines (max 3).".to_string(),
        "a:3:1: C: [Correctable] Acme/NoSleep: Use `travel`, not `sleep`.".to_string(),
    ];
    assert_eq!(emacs(&dir, &[]), (1, found));
    assert_eq!(emacs(&dir, &["--only", "Acme/CommentLength"]).1.len(), 1);
    assert_eq!(emacs(&dir, &["--except", "Acme"]), (0, vec![]));
    assert_eq!(run(&program(), &dir, &["-a", "test"]).0, 0);
    assert_eq!(fs::read_to_string(dir.join("test/a.rb")).unwrap(), SLEEPY.replace("sleep", "travel"));
    assert!(!dir.join("ran").exists(), "started Ruby");
}

/// A gem without metadata names its class in the config; that must not look the gem up.
#[test]
fn a_plugin_class_name_starts_no_ruby() {
    let config = ACME_ONLY.replace(
        "plugins: rubocop-acme",
        "plugins:\n  - rubocop-acme:\n      require_path: ./lib/acme\n      plugin_class_name: Acme::Plugin",
    );
    let dir = project("class-name", &config, &[("test/a.rb", SLEEPY)]);
    assert_eq!(emacs(&dir, &[]).1.len(), 1);
    assert!(!dir.join("ran").exists(), "started Ruby");
}

#[test]
fn options_come_from_the_project_over_the_default() {
    let config = format!("{ACME_ONLY}Acme/NoSleep:\n  Replacement: wait\n  Severity: error\n");
    let dir = project("options", &config, &[("test/a.rb", SLEEPY)]);
    let found = "a:3:1: E: [Correctable] Acme/NoSleep: Use `wait`, not `sleep`.".to_string();
    assert_eq!(emacs(&dir, &[]), (1, vec![found]));
    // Config validation knows the plugin's cops and parameters.
    for (yaml, said) in [
        ("Acme/NoSlep:\n  Enabled: true\n", "unrecognized cop or department Acme/NoSlep"),
        ("Acme/NoSleep:\n  Replace: x\n", "Acme/NoSleep does not support Replace parameter"),
    ] {
        fs::write(dir.join(".rubocop.yml"), format!("{ACME_ONLY}{yaml}")).unwrap();
        let (_, _, err) = run(&program(), &dir, &[]);
        assert!(err.contains(said), "{err}");
        assert!(!err.contains("RuboCop"), "{err}");
    }
}

#[test]
fn directives_know_the_department() {
    let disabled = |d: &str| format!("# frozen_string_literal: true\n\nsleep 1 # rubocop:disable {d}\n");
    let unused = "# frozen_string_literal: true\n\nwait 1 # rubocop:disable Acme/NoSleep\n";
    let config = ACME_ONLY
        .replace("Acme:\n", "  NewCops: disable\nLint/RedundantCopDisableDirective:\n  Enabled: true\nAcme:\n");
    let dir = project(
        "directives",
        &config,
        &[
            ("test/all.rb", &disabled("all")),
            ("test/dept.rb", &disabled("Acme")),
            ("test/cop.rb", &disabled("Acme/NoSleep")),
            ("test/typo.rb", unused),
        ],
    );
    let (status, found) = emacs(&dir, &[]);
    let message = "Lint/RedundantCopDisableDirective: Unnecessary disabling of `Acme/NoSleep`.";
    assert_eq!((status, found), (1, vec![format!("typo:3:8: W: [Correctable] {message}")]));
}

/// Style/DirectiveScope starts from the cops the config turns off.
#[test]
fn a_built_in_cop_sees_the_plugins_cops() {
    let config = ACME_ONLY.replace("Acme:\n  Enabled: true\n", "Style/DirectiveScope:\n  Enabled: true\n");
    let source = "# rubocop:enable Acme/CommentLength\nfoo\n# rubocop:disable Acme/CommentLength\n";
    let dir = project("built-in", &config, &[("a.rb", source)]);
    let (_, found) = emacs(&dir, &["--only", "Style/DirectiveScope"]);
    assert!(found.len() == 1 && found[0].contains("Use `enable-next`"), "{found:?}");
}

#[test]
fn the_command_line_describes_the_plugin() {
    let dir = project("describe", ACME_ONLY, &[("test/a.rb", SLEEPY)]);
    let out = |args: &[&str]| run(&program(), &dir, args).1;
    assert!(out(&["-V"]).contains("  - rubocop-acme 1.2.3"));
    let shown = out(&["--show-cops", "Acme/NoSleep"]);
    assert!(shown.contains("# Supports --autocorrect\nAcme/NoSleep:\n"), "{shown}");
    assert!(shown.contains("  Replacement: travel\n"), "{shown}");
    assert!(out(&["--list-enabled-cops-for", "."]).contains("Acme/CommentLength"));
    assert!(out(&["--explain", "Acme/NoSleep"]).contains("Tests must not sleep."));
    assert!(!dir.join("ran").exists(), "started Ruby");
}

/// A cop the plugin's default.yml has and its Rust does not is RuboCop's to run, alone.
#[cfg(unix)]
#[test]
fn a_cop_not_ported_goes_to_rubocop() {
    let config = ACME_ONLY.replace("Acme:\n  Enabled: true\n", "Acme/NotPorted:\n  Enabled: true\n");
    let dir = project("not-ported", &config, &[("test/a.rb", SLEEPY)]);
    let (_, _, err) = run(&program(), &dir, &[]);
    assert!(err.contains("rbcop: running rubocop for 1 cop it does not implement (Acme: 1)"), "{err}");
    let args = fs::read_to_string(dir.join("ran")).unwrap();
    let except: Vec<&str> = args.split_once("--except ").unwrap().1.split_once(' ').unwrap().0.split(',').collect();
    assert!(except.contains(&"Acme/NoSleep") && !except.contains(&"Acme/NotPorted"), "{args}");
}

/// Half ported, with a live RuboCop: the gem is installed and has two cops, of which RuboCop runs
/// the one without Rust and rbcop its own port of the other. RuboCop does not know the third.
#[cfg(unix)]
#[test]
fn a_half_ported_gem_runs_on_both_sides() {
    use std::process::Command;
    if !Command::new("rubocop")
        .arg("-v")
        .output()
        .is_ok_and(|o| o.stdout == format!("{}\n", rbcop::config::RUBOCOP_VERSION).as_bytes())
    {
        assert!(std::env::var_os("RBCOP_REQUIRE_RUBOCOP").is_none(), "RuboCop does not run");
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let ruby = "require 'lint_roller'\nmodule Acme\n  class Plugin < LintRoller::Plugin\n    def about = \
                LintRoller::About.new(name: 'rubocop-acme', version: '1.2.3')\n    def supported?(context) = \
                context.engine == :rubocop\n    def rules(_context) = LintRoller::Rules.new(type: :path, \
                config_format: :rubocop, value: File.join(__dir__, '../config/default.yml'))\n  end\nend\n\
                module RuboCop\n  module Cop\n    module Acme\n      %w[NoSleep NotPorted].each do |name|\n        \
                const_set(name, Class.new(Base) { def on_new_investigation = add_global_offense('Ruby.') })\n      end\n    \
                end\n  end\nend\n";
    let spec = "Gem::Specification.new do |s|\n  s.name = 'rubocop-acme'\n  s.version = '1.2.3'\n  s.summary = 'x'\n  \
                s.authors = ['x']\n  s.require_paths = ['lib']\n  \
                s.metadata = { 'default_lint_roller_plugin' => 'Acme::Plugin' }\nend\n";
    let dir = project(
        "half-ported",
        &format!("{ACME_ONLY}Acme/NotPorted:\n  Enabled: true\nAcme/CommentLength:\n  Max: 1\n"),
        &[
            ("test/a.rb", SLEEPY),
            ("gems/gems/rubocop-acme-1.2.3/lib/rubocop-acme.rb", ruby),
            (
                "gems/gems/rubocop-acme-1.2.3/config/default.yml",
                "Acme/NoSleep:\n  Enabled: true\nAcme/NotPorted:\n  Enabled: false\n",
            ),
            ("gems/specifications/rubocop-acme-1.2.3.gemspec", spec),
        ],
    );
    let gems = Command::new("ruby").args(["-e", "print Gem.path.join(':')"]).output().unwrap().stdout;
    let out = common::command(program())
        .env_remove("RBCOP_FALLBACK")
        // RuboCop resolves its cache root in it.
        .env("HOME", &dir)
        .env("GEM_PATH", format!("{}:{}", dir.join("gems").display(), String::from_utf8(gems).unwrap()))
        .args(["--cache", "false", "--format", "emacs", "test"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let found: Vec<&str> = stdout.lines().map(|l| l.split_once("a.rb:").unwrap().1).collect();
    let expected = ["1:1: C: Acme/NotPorted: Ruby.", "3:1: C: [Correctable] Acme/NoSleep: Use `travel`, not `sleep`."];
    assert_eq!(found, expected, "{stderr}");
}

/// Neither a project that does not load the plugin nor rbcop's own binary has its cops.
#[test]
fn a_config_that_does_not_name_the_plugin_is_unaffected() {
    let dir = project("unloaded", "AllCops:\n  NewCops: enable\n", &[("test/a.rb", SLEEPY)]);
    let rbcop = Path::new(env!("CARGO_BIN_EXE_rbcop"));
    for args in [&["--format", "json"][..], &["--show-cops"], &["-V"], &["--only", "Acme/NoSleep"]] {
        assert_eq!(run(&program(), &dir, args), run(rbcop, &dir, args), "{args:?}");
    }
}

struct Silent;
impl Cop for Silent {}

struct NoKind;
impl Cop for NoKind {
    fn kinds(&self) -> &'static [usize] {
        &[kind::COUNT]
    }
}

/// Its node sees the field: not zero-sized, so a `const` plugin's has several addresses.
struct Named(&'static str);
impl Cop for Named {
    fn on_file(&self, cx: &mut Cx) {
        cx.add_global(self.0);
    }
}

/// Calls its cop twice for each `sleep`.
struct Twice;
impl Cop for Twice {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }
    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["sleep", "sleep"]
    }
}

const fn plugin(name: &'static str, default_yml: &'static str, cops: &'static [Registered]) -> Plugin {
    Plugin { name, version: "0", default_yml, cops }
}

/// Everything `register` does in one process: refusals leave the table open, the first success
/// closes it.
#[test]
fn register_refuses_a_plugin_that_cannot_work() {
    const YML: &str = "Beta/Silent:\n  Enabled: true\n";
    const GAMMA: &[Registered] = &[Registered { name: "Gamma/Named", cop: &Named("Gamma.") }];
    const SILENT: Registered = Registered { name: "Beta/Silent", cop: &Silent };
    let beta = plugin("rubocop-beta", YML, &[SILENT]);
    for (plugins, said) in [
        (vec![plugin("rubocop-rails", YML, &[SILENT])], "rbcop has a plugin of this name"),
        (vec![plugin("./beta.rb", YML, &[SILENT])], "named as a gem is"),
        (vec![plugin("b", "Beta/Other:\n  Enabled: true\n", &[SILENT])], "Beta/Silent has no entry in default_yml"),
        (vec![plugin("b", "- Beta\n", &[SILENT])], "default_yml is not a mapping"),
        (vec![plugin("b", "Beta: [\n", &[SILENT])], "b: default_yml: "),
        (vec![plugin("b", YML, &[SILENT, SILENT])], "listed twice"),
        (vec![plugin("b", YML, &[Registered { name: "Beta/Silent", cop: &Twice }])], "a method twice"),
        (
            vec![plugin("b", "Style/Mine:\n  Enabled: true\n", &[Registered { name: "Style/Mine", cop: &Silent }])],
            "Style/Mine is in a department of RuboCop",
        ),
        (
            vec![plugin("b", "Rails/Mine:\n  Enabled: true\n", &[Registered { name: "Rails/Mine", cop: &Silent }])],
            "Rails/Mine is in a department of RuboCop",
        ),
        (
            vec![plugin("b", YML, &[Registered { name: "Beta/Silent", cop: &NoKind }])],
            "a node kind that does not exist",
        ),
        (vec![beta, plugin("c", YML, &[SILENT])], "c: Beta is a department of rubocop-beta"),
        (vec![beta, beta], "registered twice"),
    ] {
        let e = register(&plugins).unwrap_err();
        assert!(e.contains(said), "{said}: {e}");
    }
    let gamma = plugin("rubocop-gamma", "'Gamma/Named':\n  Enabled: true\nStyle/Not:\n  Enabled: false\n", GAMMA);
    register(&[beta, gamma, example::ACME]).unwrap();
    register(&[beta, gamma, example::ACME]).unwrap();
    register(&[gamma]).unwrap();
    let same_but_elsewhere: &'static [Registered] =
        Box::leak(Box::new([Registered { name: "Gamma/Named", cop: Box::leak(Box::new(Named("Gamma."))) }]));
    register(&[Plugin { cops: same_but_elsewhere, ..gamma }]).unwrap();
    assert!(register(&[Plugin { default_yml: "Gamma/Named: {}\n", ..gamma }]).is_err());
    let late = plugin("rubocop-late", "Late/Silent:\n  Enabled: true\n", &[]);
    assert!(register(&[late]).unwrap_err().contains("before the first config loads"));

    // The library's configs: each has the plugins it names.
    let config = |yaml: &str| Config::from_yaml(yaml, Path::new("/project/.rubocop.yml"));
    assert!(config("plugins: rubocop-beta\nBeta/Silent:\n  Enabled: false\n").is_ok());
    assert!(config("Beta/Silent:\n  Enabled: false\n").is_err_and(|e| e.contains("unrecognized cop")));
    assert!(rbcop::cops().iter().any(|c| c.name == "Beta/Silent"));

    let sleep = CopTest::new(&example::ACME, "Acme/NoSleep").path("test/a_test.rb");
    sleep.expect_correction("x = 'é'; sleep 1\n         ^^^^^ Use `travel`, not `sleep`.\n", "x = 'é'; travel 1\n");
    sleep.expect_no_offenses("clock.sleep 1\n");
    let length = CopTest::new(&example::ACME, "Acme/CommentLength").config("Acme/CommentLength:\n  Max: 1\n");
    length.expect_offense("# é\n^^^ Comment has 2 [...]\n# b\n\nx = 1 # c\n");

    // CopTest says what a cop did, and does not pass one it did not run.
    let test = CopTest::new(&beta, "Beta/Silent");
    test.expect_no_offenses("x = 1\n");
    let panics = |f: &dyn Fn()| {
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_err();
        e.downcast_ref::<String>().unwrap().clone()
    };
    assert_eq!(
        panics(&|| test.expect_offense("x = 1\n^ No.\n")),
        "Beta/Silent: expected\n\nx = 1\n^ No.\n\nbut found\n\nx = 1\n"
    );
    assert!(panics(&|| test.expect_no_offenses("x = (\n")).contains("(Using Ruby"));
    assert!(panics(&|| test.expect_offense("x = 1\n")).contains("use expect_no_offenses"));
    let elsewhere = CopTest::new(&example::ACME, "Acme/NoSleep");
    assert!(panics(&|| elsewhere.expect_no_offenses("sleep 1\n")).contains("does not run on example.rb"));
    let typo = CopTest::new(&example::ACME, "Acme/CommentLength").config("Acme/CommentLength:\n  Mxa: 1\n");
    assert!(panics(&|| typo.expect_no_offenses("x = 1\n")).contains("does not support Mxa"));
    assert!(panics(&|| drop(CopTest::new(&beta, "Beta/Other"))).contains("has no cop Beta/Other"));
}
