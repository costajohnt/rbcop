//! Cops rbcop cannot run: the stderr notice, and RBCOP_FALLBACK=1 (src/cli/fallback.rs) compared with
//! a live RuboCop 1.93.0 when one is on PATH.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const COP: &str = r#"module RuboCop
  module Cop
    module Custom
      class NoFoo < Base
        extend AutoCorrector
        MSG = "Avoid `foo`.	Tab and \\ backslash."
        def on_send(node)
          return unless node.method?(:foo) && node.receiver.nil?
          add_offense(node.loc.selector) { |c| c.replace(node.loc.selector, 'bar') }
        end
      end
    end
  end
end
"#;

const CONFIG: &str = "require:\n  - ./no_foo.rb\nAllCops:\n  NewCops: enable\n  SuggestExtensions: false\n";

/// A test project directory, removed when dropped (also when the test fails).
struct Project(PathBuf);

impl std::ops::Deref for Project {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<Path> for Project {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<std::ffi::OsStr> for Project {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_os_str()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project(name: &str) -> Project {
    let dir = std::env::temp_dir().join(format!("rbcop-fallback-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // The CI runner's TEMP has an 8.3 name (RUNNER~1), which rbcop expands and Ruby does not.
    let dir = if cfg!(windows) { rbcop::config::without_verbatim(dir.canonicalize().unwrap()) } else { dir };
    fs::write(dir.join("Gemfile"), "").unwrap();
    fs::write(dir.join("no_foo.rb"), COP).unwrap();
    fs::write(dir.join(".rubocop.yml"), CONFIG).unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo(1)\nx = \"é\"; foo 2\nputs x\n").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo(3)\n").unwrap();
    Project(dir)
}

/// With the platform's own line endings: RuboCop runs live here.
fn command(program: &str) -> Command {
    let mut cmd = common::command(program);
    cmd.env_remove("RBCOP_TEST_LF");
    cmd
}

fn rbcop(dir: &Path, fallback: bool, args: &[&str]) -> Output {
    let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
    // RuboCop needs an existing HOME (CacheConfig.root_dir); the project has no user config.
    cmd.env("HOME", dir);
    if fallback {
        cmd.env("RBCOP_FALLBACK", "1");
    }
    cmd.args(args).current_dir(dir).output().unwrap()
}

fn rubocop(dir: &Path, args: &[&str]) -> Output {
    command("rubocop").env("HOME", dir).args(args).current_dir(dir).output().unwrap()
}

/// RBCOP_REQUIRE_RUBOCOP (CI): fail rather than skip when RuboCop does not run.
fn have_rubocop() -> bool {
    let out = command("rubocop").env("HOME", std::env::temp_dir()).arg("-v").output();
    let found = out.as_ref().is_ok_and(|o| text(&o.stdout).trim_end() == rbcop::config::RUBOCOP_VERSION);
    assert!(found || std::env::var_os("RBCOP_REQUIRE_RUBOCOP").is_none(), "rubocop -v: {out:?}");
    found
}

/// Ruby on Windows ends the lines it prints with CRLF, rbcop with LF.
fn text(b: &[u8]) -> String {
    let text = String::from_utf8_lossy(b);
    if cfg!(windows) { text.replace("\r\n", "\n") } else { text.into_owned() }
}

#[test]
fn diff_does_not_suggest_the_rubocop_fallback() {
    let dir = project("diff-notice");
    for (args, flag) in [(&["--diff"][..], "--diff"), (&["--diff", "--no-ruby"], "--no-ruby")] {
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        // No RuboCop on PATH: installing one would not help either.
        cmd.env_remove("RBCOP_FALLBACK").env("PATH", dir.join("empty")).env("HOME", &dir);
        let out = cmd.args(args).args(["-a", "a.rb"]).current_dir(&dir).output().unwrap();
        assert_eq!(
            text(&out.stderr),
            format!(
                "rbcop: not running cops from Ruby code the config requires; {flag} keeps RuboCop from running them\n"
            )
        );
    }
}

#[test]
fn required_ruby_code_is_named_on_stderr() {
    let dir = project("notice");
    let out = rbcop(&dir, false, &["-f", "e"]);
    assert_eq!(
        text(&out.stderr),
        "rbcop: not running cops from Ruby code the config requires; set RBCOP_FALLBACK=1 to run them with RuboCop\n"
    );
    assert!(!text(&out.stdout).contains("Avoid"), "{}", text(&out.stdout));
    // Required code may define any cop, so --only does not silence it.
    let out = rbcop(&dir, false, &["-f", "e", "--only", "Style/StringLiterals"]);
    assert!(text(&out.stderr).contains("cops from Ruby code"), "{}", text(&out.stderr));
    // A plugin's cops are counted by department: a fake plugin gem found through GEM_PATH.
    let gems = dir.join("gems");
    fs::create_dir_all(gems.join("specifications")).unwrap();
    fs::create_dir_all(gems.join("gems/rubocop-fake-0.1.0/config")).unwrap();
    // The feature `plugins:` requires.
    fs::create_dir_all(gems.join("gems/rubocop-fake-0.1.0/lib")).unwrap();
    fs::write(gems.join("gems/rubocop-fake-0.1.0/lib/rubocop-fake.rb"), "").unwrap();
    fs::write(
        gems.join("specifications/rubocop-fake-0.1.0.gemspec"),
        "Gem::Specification.new { |s| s.name = 'rubocop-fake'; s.version = '0.1.0'; \
         s.metadata = { 'default_lint_roller_plugin' => 'RuboCop::Fake::Plugin' } }\n",
    )
    .unwrap();
    fs::write(
        gems.join("gems/rubocop-fake-0.1.0/config/default.yml"),
        "Fake/One:\n  Enabled: true\nFake/Two:\n  Enabled: true\nFake/Off:\n  Enabled: false\nFake/Sub:\n  Enabled: \
         false\nFake/Sub/Three:\n  Enabled: true\n",
    )
    .unwrap();
    // A nested department (rubocop-i18n's I18n/GetText) is not a cop, enabled or not (#423).
    fs::write(
        dir.join(".rubocop.yml"),
        "plugins:\n  - rubocop-fake\nAllCops:\n  NewCops: enable\nFake/Sub:\n  Enabled: true\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("GEM_PATH", &gems).args(args).current_dir(&dir).output().unwrap()
    };
    let out = run(&["-f", "e", "a.rb"]);
    // Without a ruby on PATH the gem cannot be found.
    if !text(&out.stderr).contains("cannot run ruby") {
        assert_eq!(
            text(&out.stderr),
            "rbcop: not running 3 cops it does not implement (Fake: 2, Fake/Sub: 1); set RBCOP_FALLBACK=1 to run \
             them with RuboCop\n"
        );
        // ...and --only/--except leave out what they deselect.
        let out = run(&["-f", "e", "--except", "Fake/One", "a.rb"]);
        assert!(text(&out.stderr).contains("(Fake: 1, Fake/Sub: 1)"), "{}", text(&out.stderr));
        let out = run(&["-f", "e", "--only", "Style/StringLiterals", "a.rb"]);
        assert_eq!(text(&out.stderr), "");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A lockfile with a newer plugin or RuboCop than rbcop implements: the config may name that
/// release's cops. Enabled ones are RuboCop's to run; any other unknown name stays an error.
#[test]
fn cops_of_newer_releases_are_not_unrecognized() {
    let dir = project("newer");
    let setup = |gem: &str, version: &str, config: &str| {
        let lock = format!("GEM\n  remote: https://rubygems.org/\n  specs:\n    {gem} ({version})\n");
        fs::write(dir.join("Gemfile.lock"), lock).unwrap();
        let all = "plugins:\n  - rubocop-minitest\nAllCops:\n  NewCops: disable\n  SuggestExtensions: false\n";
        fs::write(dir.join(".rubocop.yml"), format!("{all}{config}")).unwrap();
    };
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nputs 1 # rubocop:disable Minitest/Zzz\n").unwrap();
    let run = |args: &[&str]| {
        let mut cmd = common::command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("HOME", &*dir).env("RBCOP_FALLBACK", "0").args(["-f", "e", "a.rb"]).args(args);
        let out = cmd.current_dir(&dir).output().unwrap();
        (out.status.code(), text(&out.stdout), text(&out.stderr))
    };
    let pin = rbcop::helpers::cop_registry::native_plugin("rubocop-minitest").unwrap().version;
    let known = |gem: &str, ours: &str, cop: &str| {
        format!("Warning: rbcop: the lockfile has {gem} 99.1.0, rbcop implements {ours}: it does not know {cop}\n")
    };
    let notice = "rbcop: not running cops from Ruby code the config requires; set RBCOP_FALLBACK=1 to run them with \
                  RuboCop\n";
    let minitest = known("rubocop-minitest", pin, "Minitest/Zzz");

    // Disabled: nothing to run. The directive naming it is not judged.
    setup("rubocop-minitest", "99.1.0", "Minitest/Zzz:\n  Enabled: false\n");
    assert_eq!(run(&[]), (Some(0), String::new(), minitest.clone()));
    // Enabled: left to RuboCop.
    setup("rubocop-minitest", "99.1.0", "Minitest/Zzz:\n  Enabled: true\n");
    assert_eq!(run(&[]), (Some(0), String::new(), format!("{minitest}{notice}")));
    // Disabled in an inherited file, enabled in the one that inherits it.
    fs::write(dir.join("todo.yml"), "Minitest/Zzz:\n  Enabled: false\n").unwrap();
    setup("rubocop-minitest", "99.1.0", "inherit_from: todo.yml\nMinitest/Zzz:\n  Enabled: true\n");
    let (code, _, err) = run(&[]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!((err.matches("it does not know").count(), err.contains(notice)), (1, true), "{err}");
    // A newer RuboCop.
    setup("rubocop", "99.1.0", "Style/Zzz:\n  Enabled: false\n");
    let core = known("rubocop", rbcop::config::RUBOCOP_VERSION, "Style/Zzz");
    assert_eq!(
        run(&["--except", "Lint/CopDirectiveSyntax,Lint/RedundantCopDisableDirective"]),
        (Some(0), String::new(), core)
    );
    // The version rbcop implements, an older one, and a department the newer gem does not have.
    for (gem, version, cop) in [
        ("rubocop-minitest", pin, "Minitest/Zzz"),
        ("rubocop-minitest", "0.1.0", "Minitest/Zzz"),
        ("rubocop-minitest", "99.1.0", "Minitezt/Zzz"),
        ("rubocop-minitest", "99.1.0", "Style/Zzz"),
        ("rubocop-graphql", "99.1.0", "GraphQL/Zzz"),
    ] {
        setup(gem, version, &format!("{cop}:\n  Enabled: false\n"));
        let (code, _, err) = run(&[]);
        assert_eq!(code, Some(2), "{gem} {version} {cop}: {err}");
        assert!(err.contains(&format!("unrecognized cop or department {cop}")), "{gem} {version} {cop}: {err}");
    }
}

/// A lockfile whose RuboCop or loaded plugins are not the versions rbcop implements: one line on
/// stderr; stdout and the exit status stay as they were.
#[test]
fn other_locked_versions_are_named() {
    let dir = project("versions");
    let config = "plugins:\n  - rubocop-minitest\nAllCops:\n  NewCops: disable\n  SuggestExtensions: false\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nputs 1\n").unwrap();
    let lock = |rubocop: &str, minitest: &str| {
        let specs = format!("    rubocop ({rubocop})\n    rubocop-minitest ({minitest})\n    rubocop-rspec (0.1.0)\n");
        fs::write(dir.join("Gemfile.lock"), format!("GEM\n  remote: https://rubygems.org/\n  specs:\n{specs}"))
            .unwrap();
    };
    let run = |args: &[&str], notice: &str| {
        let mut cmd = common::command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("HOME", &*dir).env("RBCOP_VERSION_NOTICE", notice).args(["-f", "e"]).args(args);
        let out = cmd.current_dir(&dir).stdin(std::process::Stdio::null()).output().unwrap();
        assert_eq!((out.status.code(), text(&out.stdout)), (Some(0), String::new()), "{}", text(&out.stderr));
        text(&out.stderr)
    };
    let core = rbcop::config::RUBOCOP_VERSION;
    let minitest = rbcop::helpers::cop_registry::native_plugin("rubocop-minitest").unwrap().version;
    let line = |gems: &str| {
        format!("rbcop: the lockfile has {gems}: offenses can differ; set RBCOP_VERSION_NOTICE=0 to hide this\n")
    };
    // The same versions, or no lockfile. rubocop-rspec is not loaded, so it does not count.
    assert_eq!(run(&["a.rb"], ""), "");
    lock(core, minitest);
    assert_eq!(run(&["a.rb"], ""), "");
    // Older and newer ones.
    lock("1.80.0", minitest);
    let old_core = format!("rubocop 1.80.0 (rbcop implements {core})");
    assert_eq!(run(&["a.rb"], ""), line(&old_core));
    lock("1.80.0", "99.1.0");
    let both = line(&format!("{old_core}, rubocop-minitest 99.1.0 (rbcop implements {minitest})"));
    assert_eq!(run(&["a.rb"], ""), both);
    assert_eq!(run(&["-a", "a.rb"], "1"), both);
    // Turned off, and in an editor.
    assert_eq!(run(&["a.rb"], "0"), "");
    assert_eq!(run(&["a.rb"], "off"), "");
    assert_eq!(run(&["--editor-mode", "a.rb"], ""), "");
}

/// A `require:` entry RuboCop cannot load (FeatureLoader's LoadError) stops the run with exit 2
/// before anything is inspected, whether a gem, a `./` path or a bare relative path (a $LOAD_PATH
/// feature, not a project file).
#[test]
fn unloadable_requires_abort() {
    let dir = project("unloadable");
    for (entry, message) in [
        ("./nope.rb", format!("{}/./nope.rb", rbcop::config::ruby_path(&dir.canonicalize().unwrap()))),
        ("no_foo.rb", "no_foo.rb".to_string()),
        ("rbcop_no_such_gem_x", "rbcop_no_such_gem_x".to_string()),
    ] {
        fs::write(dir.join(".rubocop.yml"), format!("require:\n  - {entry}\n")).unwrap();
        let out = rbcop(&dir, false, &["-f", "e"]);
        if text(&out.stderr).contains("cannot run ruby") {
            continue;
        }
        assert_eq!(text(&out.stderr), format!("cannot load such file -- {message}\n"), "{entry}");
        assert_eq!(text(&out.stdout), "", "{entry}");
        assert_eq!(out.status.code(), Some(2), "{entry}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// `require:` of a feature path inside a gem (`rubocop/require_tools`) loads that gem, whose cop
/// classes register even without a config/default.yml.
#[test]
fn required_feature_path_registers_its_gems_cops() {
    let dir = project("feature-path");
    let gems = dir.join("gems");
    let gem = gems.join("gems/rubocop-fake_tools-0.1.0");
    fs::create_dir_all(gems.join("specifications")).unwrap();
    fs::create_dir_all(gem.join("lib/rubocop/cop/fake_tools")).unwrap();
    fs::write(
        gems.join("specifications/rubocop-fake_tools-0.1.0.gemspec"),
        "Gem::Specification.new { |s| s.name = 'rubocop-fake_tools'; s.version = '0.1.0' }\n",
    )
    .unwrap();
    fs::write(gem.join("lib/rubocop/fake_tools.rb"), "require_relative 'cop/fake_tools/one'\n").unwrap();
    fs::write(
        gem.join("lib/rubocop/cop/fake_tools/one.rb"),
        "module RuboCop\n  module Cop\n    module FakeTools\n      class One < Base\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(dir.join(".rubocop.yml"), "require:\n  - rubocop/fake_tools\nAllCops:\n  NewCops: enable\n").unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nputs 1 # rubocop:disable FakeTools/Nope\n").unwrap();
    let run = |args: &[&str]| {
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("GEM_PATH", &gems).args(args).current_dir(&dir).output().unwrap()
    };
    let out = run(&["-f", "e", "a.rb"]);
    if !text(&out.stderr).contains("cannot run ruby") {
        assert_eq!(
            text(&out.stderr),
            "rbcop: not running 1 cop it does not implement (FakeTools: 1); set RBCOP_FALLBACK=1 to run them with \
             RuboCop\n"
        );
        assert!(text(&out.stdout).contains("Unknown cop name `FakeTools/Nope`"), "{}", text(&out.stdout));
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A plain `require:` (a gem that is not a lint_roller plugin) loads only the files the feature
/// reaches: a namespace-only file registers no cops and merges no config (#499), the gem's main
/// file registers its cops and, through its Inject.defaults!, its config. Under `plugins:` such a
/// gem fails to load as a plugin, exit 2 (#498).
#[test]
fn plain_require_loads_what_the_feature_requires() {
    let dir = project("plain-require");
    let gems = dir.with_extension("gems");
    let _ = fs::remove_dir_all(&gems);
    let gem = gems.join("gems/rubocop-fake_ns-0.1.0");
    fs::create_dir_all(gems.join("specifications")).unwrap();
    fs::create_dir_all(gem.join("config")).unwrap();
    fs::create_dir_all(gem.join("lib/rubocop/fake_ns")).unwrap();
    fs::create_dir_all(gem.join("lib/rubocop/cop/fake_ns")).unwrap();
    fs::write(
        gems.join("specifications/rubocop-fake_ns-0.1.0.gemspec"),
        "Gem::Specification.new { |s| s.name = 'rubocop-fake_ns'; s.version = '0.1.0' }\n",
    )
    .unwrap();
    fs::write(
        gem.join("config/default.yml"),
        "FakeNs/One:\n  Enabled: true\nStyle/StringLiterals:\n  Enabled: false\n",
    )
    .unwrap();
    fs::write(gem.join("lib/rubocop/fake_ns.rb"), "module RuboCop\n  module FakeNs\n  end\nend\n").unwrap();
    fs::write(
        gem.join("lib/rubocop/fake_ns/plugin.rb"),
        "module RuboCop\n  module FakeNs\n    class Plugin < LintRoller::Plugin\n    end\n  end\nend\n",
    )
    .unwrap();
    // Sets the default configuration only from a method RuboCop would call later (standard's
    // plugin, #518): requiring it merges nothing.
    fs::write(
        gem.join("lib/rubocop/fake_ns/later.rb"),
        "require_relative 'inject'\nmodule RuboCop\n  module FakeNs\n    def self.later\n      \
         ConfigLoader.instance_variable_set(:@default_configuration, nil)\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(
        gem.join("lib/rubocop-fake_ns.rb"),
        "require 'rubocop'\nrequire_relative 'rubocop/fake_ns'\nrequire_relative 'rubocop/fake_ns/plugin'\n\
         require_relative 'rubocop/fake_ns/inject'\n\
         RuboCop::FakeNs::Inject.defaults!\nrequire 'rubocop/cop/fake_ns/one'\n",
    )
    .unwrap();
    fs::write(
        gem.join("lib/rubocop/fake_ns/inject.rb"),
        "module RuboCop\n  module FakeNs\n    module Inject\n      def self.defaults!\n        \
         ConfigLoader.instance_variable_set(:@default_configuration, nil)\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(
        gem.join("lib/rubocop/cop/fake_ns/one.rb"),
        "module RuboCop\n  module Cop\n    module FakeNs\n      class One < Base\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nputs 1 # rubocop:disable FakeNs/One\nputs \"x\"\n")
        .unwrap();
    let run = |config: &str| {
        fs::write(dir.join(".rubocop.yml"), format!("{config}AllCops:\n  NewCops: enable\n")).unwrap();
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("GEM_PATH", &gems).args(["-f", "e", "a.rb"]).current_dir(&dir).output().unwrap()
    };
    let out = run("require:\n  - rubocop/fake_ns\n");
    // Without a ruby on PATH the gem cannot be found.
    if !text(&out.stderr).contains("cannot run ruby") {
        assert_eq!(text(&out.stderr), "");
        assert!(text(&out.stdout).contains("Unknown cop name `FakeNs/One`"), "{}", text(&out.stdout));
        assert!(text(&out.stdout).contains("Style/StringLiterals"), "{}", text(&out.stdout));
        let out = run("require:\n  - rubocop/fake_ns/later\n");
        assert_eq!(text(&out.stderr), "");
        assert!(text(&out.stdout).contains("Style/StringLiterals"), "{}", text(&out.stdout));
        let out = run("require:\n  - rubocop-fake_ns\n");
        assert_eq!(
            text(&out.stderr),
            "rbcop: not running 1 cop it does not implement (FakeNs: 1); set RBCOP_FALLBACK=1 to run them with \
             RuboCop\n"
        );
        assert!(!text(&out.stdout).contains("Unknown cop name"), "{}", text(&out.stdout));
        assert!(!text(&out.stdout).contains("Style/StringLiterals"), "{}", text(&out.stdout));
        let out = run("plugins:\n  - rubocop-fake_ns\n");
        assert_eq!(
            text(&out.stderr),
            "Error: Failed to load plugin `rubocop-fake_ns` because the corresponding plugin class could not be \
             determined for instantiation.\nTry upgrading it first (e.g., `bundle update rubocop-fake_ns`).\nIf \
             `rubocop-fake_ns` is not yet a plugin, use `require: rubocop-fake_ns` instead of `plugins: \
             rubocop-fake_ns` in your configuration.\n\nFor further assistance, check with the developer regarding \
             the following points:\nhttps://docs.rubocop.org/rubocop/plugin_migration_guide.html\n"
        );
        assert_eq!(text(&out.stdout), "");
        assert_eq!(out.status.code(), Some(2));
        // Named with its plugin class, it loads.
        let named = |class: &str| run(&format!("plugins:\n  - rubocop-fake_ns:\n      plugin_class_name: {class}\n"));
        let out = named("RuboCop::FakeNs::Plugin");
        assert!(text(&out.stderr).contains("not running 1 cop it does not implement"), "{}", text(&out.stderr));
        // A name that is no constant, or a module, ends the run (#530). A class in a file the gem's
        // require does not reach is no constant either (#768).
        fs::write(
            gem.join("lib/rubocop/fake_ns/unrequired.rb"),
            "module RuboCop\n  module FakeNs\n    class Unrequired < LintRoller::Plugin\n    end\n  end\nend\n",
        )
        .unwrap();
        for (class, want) in [
            (
                "Nope::Plugin",
                "Failed while configuring plugin `rubocop-fake_ns': no constant with name `Nope::Plugin' was found.\n",
            ),
            (
                "RuboCop::FakeNs::Unrequired",
                "Failed while configuring plugin `rubocop-fake_ns': no constant with name \
                 `RuboCop::FakeNs::Unrequired' was found.\n",
            ),
            ("RuboCop::FakeNs", "undefined method 'new' for module RuboCop::FakeNs\n"),
        ] {
            let out = named(class);
            assert_eq!(text(&out.stderr), want);
            assert_eq!(out.status.code(), Some(2));
        }
        // Inject.defaults! however the main file spells the call, but not in a heredoc (#531).
        for (call, merged) in [
            ("::RuboCop::FakeNs::Inject.defaults!\n", true),
            ("module RuboCop\n  module FakeNs\n    Inject.defaults!\n  end\nend\n", true),
            ("x = 1; RuboCop::FakeNs::Inject.defaults!\n", true),
            ("USAGE = <<~TXT\nRuboCop::FakeNs::Inject.defaults!\nTXT\n", false),
        ] {
            fs::write(
                gem.join("lib/rubocop-fake_ns.rb"),
                format!(
                    "require 'rubocop'\nrequire_relative 'rubocop/fake_ns'\nrequire_relative 'rubocop/fake_ns/plugin'\n\
                     require_relative 'rubocop/fake_ns/inject'\n\
                     {call}require 'rubocop/cop/fake_ns/one'\n"
                ),
            )
            .unwrap();
            let out = run("require:\n  - rubocop-fake_ns\n");
            assert_eq!(text(&out.stdout).contains("Style/StringLiterals"), !merged, "{call:?}: {}", text(&out.stdout));
        }
        // Any Inject method, merging the file its constant names (rubocop-github's
        // default_defaults! and config/default_cops.yml, #558).
        fs::write(
            gem.join("config/default_cops.yml"),
            "FakeNs/One:\n  Enabled: true\nStyle/StringLiterals:\n  Enabled: false\n",
        )
        .unwrap();
        fs::write(gem.join("config/default.yml"), "FakeNs/One:\n  Enabled: true\n").unwrap();
        fs::write(
            gem.join("lib/rubocop/fake_ns/inject.rb"),
            "module RuboCop\n  module FakeNs\n    CONFIG_DEFAULT = PROJECT_ROOT.join(\"config\", \"default_cops.yml\").freeze\n    \
             module Inject\n      def self.default_defaults!\n        _load_config(CONFIG_DEFAULT)\n      end\n\n      \
             def self._load_config(path)\n        ConfigLoader.instance_variable_set(:@default_configuration, path)\n      \
             end\n    end\n  end\nend\n",
        )
        .unwrap();
        fs::write(
            gem.join("lib/rubocop-fake_ns.rb"),
            "require 'rubocop'\nrequire_relative 'rubocop/fake_ns'\nrequire_relative 'rubocop/fake_ns/plugin'\n\
             require_relative 'rubocop/fake_ns/inject'\n\
             RuboCop::FakeNs::Inject.default_defaults!\nrequire 'rubocop/cop/fake_ns/one'\n",
        )
        .unwrap();
        let out = run("require:\n  - rubocop-fake_ns\n");
        assert!(!text(&out.stdout).contains("Style/StringLiterals"), "{}", text(&out.stdout));
        // A native plugin's plugin_class_name is looked up too (#556, #568).
        let perf = gems.join("gems/rubocop-performance-99.0.0");
        fs::create_dir_all(perf.join("lib/rubocop/performance")).unwrap();
        fs::write(
            gems.join("specifications/rubocop-performance-99.0.0.gemspec"),
            "Gem::Specification.new { |s| s.name = 'rubocop-performance'; s.version = '99.0.0'; \
             s.metadata = { 'default_lint_roller_plugin' => 'RuboCop::Performance::Plugin' } }\n",
        )
        .unwrap();
        fs::write(perf.join("lib/rubocop-performance.rb"), "require_relative 'rubocop/performance/plugin'\n").unwrap();
        fs::write(
            perf.join("lib/rubocop/performance/plugin.rb"),
            "module RuboCop\n  module Performance\n    class Plugin < LintRoller::Plugin\n    end\n  end\nend\n",
        )
        .unwrap();
        let native =
            |class: &str| run(&format!("plugins:\n  - rubocop-performance:\n      plugin_class_name: {class}\n"));
        assert_ne!(native("RuboCop::Performance::Plugin").status.code(), Some(2));
        for (class, want) in [
            (
                "Nope",
                "Failed while configuring plugin `rubocop-performance': no constant with name `Nope' was found.\n",
            ),
            ("RuboCop::Performance", "undefined method 'new' for module RuboCop::Performance\n"),
        ] {
            let out = native(class);
            assert_eq!(text(&out.stderr), want);
            assert_eq!(out.status.code(), Some(2));
        }
        // Kernel.const_get also sees the constants of the plugins loaded before (#590): a plugin
        // class loads, another class is no plugin.
        let after_fake = |class: &str| {
            run(&format!(
                "plugins:\n  - rubocop-fake_ns:\n      plugin_class_name: RuboCop::FakeNs::Plugin\n  - rubocop-performance:\n      \
                 plugin_class_name: {class}\n"
            ))
        };
        assert_ne!(after_fake("RuboCop::FakeNs::Plugin").status.code(), Some(2));
        for (class, want) in [
            (
                "RuboCop::Cop::FakeNs::One",
                "undefined method 'supported?' for an instance of RuboCop::Cop::FakeNs::One\n",
            ),
            ("LintRoller::Rules", "unknown keywords: enabled, require_path, plugin_class_name\n"),
        ] {
            let out = after_fake(class);
            assert_eq!(text(&out.stderr), want);
            assert_eq!(out.status.code(), Some(2));
        }
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&gems);
}

/// rbcop under RBCOP_FALLBACK=1 and RuboCop print the same stdout and stderr and exit alike.
fn same(dir: &Path, env: &[(&str, &str)], args: &[&str]) {
    same_with(dir, env, args, false);
}

/// `same` with RuboCop's result cache on too (both caches under HOME, `dir`).
fn same_cached(dir: &Path, env: &[(&str, &str)], args: &[&str]) {
    same_with(dir, env, args, true);
}

fn same_with(dir: &Path, env: &[(&str, &str)], args: &[&str], cache: bool) {
    let mut ours = command(env!("CARGO_BIN_EXE_rbcop"));
    ours.env("HOME", dir).env("RBCOP_FALLBACK", "1");
    let mut theirs = command("rubocop");
    theirs.env("HOME", dir);
    if !cache {
        theirs.args(["--cache", "false"]);
    }
    for (k, v) in env {
        ours.env(k, v);
        theirs.env(k, v);
    }
    let ours = ours.args(args).current_dir(dir).output().unwrap();
    let theirs = theirs.args(args).current_dir(dir).output().unwrap();
    // The JSON formatter's metadata names the Ruby RuboCop runs on; rbcop names the one its
    // recordings use (docs/known-gaps.md), so a RuboCop on another Ruby differs only there.
    let ruby = regex::Regex::new(r#""ruby_version":"[^"]*","ruby_patchlevel":"[^"]*""#).unwrap();
    let stdout = |o: &Output| ruby.replace_all(&text(&o.stdout), "RUBY").into_owned();
    assert_eq!(stdout(&ours), stdout(&theirs), "{env:?} {args:?}");
    assert_eq!(text(&ours.stderr), text(&theirs.stderr), "{env:?} {args:?}");
    assert_eq!(ours.status.code(), theirs.status.code(), "{env:?} {args:?}");
}

#[test]
fn fallback_forwards_the_command_line() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("flags");
    fs::write(dir.join("c.rb"), "# frozen_string_literal: true\n\nfoo(1) # rubocop:disable Custom/NoFoo\n").unwrap();
    // A pending custom cop runs under `NewCops: enable`, of AllCops or of its department (#413).
    let dept_new_cops = "require:\n  - ./no_foo.rb\nAllCops:\n  SuggestExtensions: false\nCustom:\n  NewCops: enable\n";
    for config in [CONFIG, dept_new_cops] {
        fs::write(dir.join(".rubocop.yml"), format!("{config}Custom/NoFoo:\n  Enabled: pending\n")).unwrap();
        for flags in [&[][..], &["--disable-pending-cops"], &["--enable-pending-cops"]] {
            same(&dir, &[], &[&["-f", "e", "b.rb"], flags].concat());
        }
    }
    // Without NewCops the pending-cops banner is printed once.
    fs::write(dir.join(".rubocop.yml"), "require:\n  - ./no_foo.rb\nCustom/NoFoo:\n  Enabled: pending\n").unwrap();
    same(&dir, &[], &["-f", "e", "b.rb"]);
    // #415, and --editor-mode (`AutoCorrect: contextual` is not correctable under it).
    fs::write(dir.join(".rubocop.yml"), format!("{CONFIG}Custom/NoFoo:\n  AutoCorrect: contextual\n")).unwrap();
    for flag in ["--ignore-disable-comments", "--editor-mode"] {
        same(&dir, &[], &["-f", "e", flag, "b.rb", "c.rb"]);
    }
    // The child reads neither `.rubocop` nor RUBOCOP_OPTS a second time (#414).
    for opts in ["--format progress", "--format json", "--stderr", "-f s --stderr"] {
        fs::write(dir.join(".rubocop"), format!("{opts}\n")).unwrap();
        same(&dir, &[], &["a.rb"]);
        fs::remove_file(dir.join(".rubocop")).unwrap();
        same(&dir, &[("RUBOCOP_OPTS", opts)], &["a.rb"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fallback_prints_config_warnings_once() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    // #416: a config warning, and the missing-department warnings for directive names (of a cop
    // rbcop implements, and of a custom one: the child warns about that one as its offense on the
    // line consults the directive).
    let dir = project("warnings");
    fs::write(dir.join(".rubocop.yml"), format!("{CONFIG}Style/StringLiterals:\n  Foo: 1\n")).unwrap();
    fs::write(dir.join("c.rb"), "# frozen_string_literal: true\n\nfoo(1) # rubocop:disable NoFoo, LineLength\n")
        .unwrap();
    // The custom cop's class is registered, so Migration/DepartmentName qualifies `NoFoo` too.
    let ours = rbcop(&dir, true, &["-f", "e", "a.rb", "c.rb"]);
    let theirs = rubocop(&dir, &["--cache", "false", "-f", "e", "a.rb", "c.rb"]);
    assert_eq!(text(&ours.stderr), text(&theirs.stderr));
    assert_eq!(text(&ours.stdout), text(&theirs.stdout));
    assert!(text(&theirs.stderr).contains("no department given for NoFoo"), "{}", text(&theirs.stderr));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fallback_fail_fast_autocorrect_stops_correcting() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    // -A -F: an uncorrectable offense in a.rb stops the run, so the fallback corrects no b.rb.
    let ours = project("ff-ours");
    let theirs = project("ff-theirs");
    for d in [&ours, &theirs] {
        fs::write(d.join("a.rb"), "# frozen_string_literal: true\n\neval('1')\n").unwrap();
    }
    let a = rbcop(&ours, true, &["-A", "-F", "-f", "e", "a.rb", "b.rb"]);
    let b = rubocop(&theirs, &["--cache", "false", "-A", "-F", "-f", "e", "a.rb", "b.rb"]);
    let rel = |s: String, d: &Path| s.replace(&rbcop::config::ruby_path(d), "DIR");
    assert_eq!(rel(text(&a.stdout), &ours), rel(text(&b.stdout), &theirs));
    assert_eq!(a.status.code(), b.status.code());
    for f in ["a.rb", "b.rb"] {
        assert_eq!(fs::read_to_string(ours.join(f)).unwrap(), fs::read_to_string(theirs.join(f)).unwrap(), "{f}");
    }
    let _ = fs::remove_dir_all(&ours);
    let _ = fs::remove_dir_all(&theirs);
}

/// RuboCop's registry holds a plugin's cop classes: one without a default.yml entry is a cop
/// (enabled), a default.yml entry without a class is not (an unknown name), and --show-cops lists
/// them with `# Supports --autocorrect` for the cops that extend AutoCorrector.
#[test]
fn plugin_cops_come_from_lib_classes() {
    let dir = project("lib-classes");
    let gems = dir.join("gems");
    let gem = gems.join("gems/rubocop-fake-0.1.0");
    fs::create_dir_all(gems.join("specifications")).unwrap();
    fs::create_dir_all(gem.join("config")).unwrap();
    fs::create_dir_all(gem.join("lib/rubocop/cop/fake")).unwrap();
    fs::write(gem.join("lib/rubocop-fake.rb"), "").unwrap();
    fs::write(
        gems.join("specifications/rubocop-fake-0.1.0.gemspec"),
        "Gem::Specification.new { |s| s.name = 'rubocop-fake'; s.version = '0.1.0'; \
         s.metadata = { 'default_lint_roller_plugin' => 'RuboCop::Fake::Plugin' } }\n",
    )
    .unwrap();
    fs::write(gem.join("config/default.yml"), "Fake/One:\n  Enabled: true\nFake/Phantom:\n  Enabled: true\n").unwrap();
    fs::write(
        gem.join("lib/rubocop/cop/fake/base.rb"),
        "module RuboCop # :nodoc:\n  module Cop\n    module Fake\n      class Base < ::RuboCop::Cop::Base\n        \
         exclude_from_registry\n        extend AutoCorrector\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(
        gem.join("lib/rubocop/cop/fake/one.rb"),
        "module RuboCop\n  module Cop\n    module Fake\n      class One < Base # :nodoc:\n        def on_send(node)\n        \
         end\n      end\n\n      class Helper < Struct.new(:a); end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(
        gem.join("lib/rubocop/cop/fake/extra.rb"),
        // a qualified AutoCorrector counts too (#611)
        "module RuboCop::Cop::Fake\n  class Extra < RuboCop::Cop::Base\n    extend ::RuboCop::Cop::AutoCorrector\n  end\nend\n",
    )
    .unwrap();
    fs::write(dir.join(".rubocop.yml"), "plugins:\n  - rubocop-fake\nAllCops:\n  NewCops: enable\n").unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nputs 1 # rubocop:disable Fake/Phantom\n").unwrap();
    let run = |args: &[&str]| {
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("GEM_PATH", &gems).args(args).current_dir(&dir).output().unwrap()
    };
    let out = run(&["-f", "e", "a.rb"]);
    // Without a ruby on PATH the gem cannot be found.
    if !text(&out.stderr).contains("cannot run ruby") {
        assert!(
            text(&out.stderr).contains("not running 2 cops it does not implement (Fake: 2)"),
            "{}",
            text(&out.stderr)
        );
        assert!(text(&out.stdout).contains("Unknown cop name `Fake/Phantom`"), "{}", text(&out.stdout));
        let out = run(&["--show-cops", "Fake/*"]);
        assert_eq!(
            text(&out.stdout),
            "# Supports --autocorrect\nFake/Extra:\n  Enabled: true\n\n# Supports --autocorrect\nFake/One:\n  Enabled: true\n\n"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fallback_output_matches_rubocop() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("report");
    // ruby-progressbar skips a redraw less than 10 ms after the previous one, so whether fuubar
    // prints an intermediate `Progress: |===` before a file's offenses depends on how fast RuboCop
    // inspected the file before it; rbcop never throttles (src/formatter/text.rs). Those redraws are
    // compared as empty lines; the offenses, the line breaks and the final full bar stay exact.
    let unthrottled = |s: String| {
        s.split_inclusive('\n')
            .map(|l| {
                let bar = l.trim_end_matches('\n').strip_prefix("Progress: |");
                if bar.is_some_and(|b| b.bytes().all(|c| c == b'=')) { "\n" } else { l }
            })
            .collect::<String>()
    };
    for format in ["simple", "emacs", "clang", "progress", "fuubar"] {
        let ours = rbcop(&dir, true, &["-f", format]);
        let theirs = rubocop(&dir, &["--cache", "false", "-f", format]);
        let (ours_out, theirs_out) = if format == "fuubar" {
            (unthrottled(text(&ours.stdout)), unthrottled(text(&theirs.stdout)))
        } else {
            (text(&ours.stdout), text(&theirs.stdout))
        };
        assert_eq!(ours_out, theirs_out, "{format}");
        assert_eq!(ours.status.code(), theirs.status.code(), "{format}");
        assert!(ours.stderr.is_empty(), "{}", text(&ours.stderr));
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A temp directory whose path has a space (a Windows user name) does not stop the fallback, and
/// a RUBYLIB already set still reaches RuboCop (#847).
#[test]
fn fallback_runs_with_a_space_in_the_temp_path() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("tmp-space");
    let tmp = dir.join("t m p");
    fs::create_dir_all(&tmp).unwrap();
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::write(dir.join("lib/from_rubylib.rb"), "").unwrap();
    fs::write(dir.join("no_foo.rb"), format!("require 'from_rubylib'\n{COP}")).unwrap();
    // The child must not read this: the preloaded file is what stops it.
    fs::write(dir.join(".rubocop"), "--format json\n").unwrap();
    let run = |mut cmd: Command| {
        for var in ["TMPDIR", "TMP", "TEMP"] {
            cmd.env(var, &tmp);
        }
        cmd.env("HOME", &*dir).env("RUBYLIB", dir.join("lib")).args(["-f", "emacs", "a.rb"]);
        cmd.current_dir(&dir).output().unwrap()
    };
    let mut ours = command(env!("CARGO_BIN_EXE_rbcop"));
    ours.env("RBCOP_FALLBACK", "1");
    let ours = run(ours);
    let mut theirs = command("rubocop");
    theirs.args(["--cache", "false"]);
    let theirs = run(theirs);
    assert_eq!(text(&ours.stdout), text(&theirs.stdout), "{}", text(&ours.stderr));
    assert_eq!(ours.status.code(), Some(1), "{}", text(&ours.stderr));
    assert!(text(&ours.stdout).contains("Custom/NoFoo"), "{}", text(&ours.stdout));
    assert_eq!(fs::read_dir(&tmp).unwrap().count(), 0, "temporary directory left behind");
}

/// A plugin rbcop does not implement that defines no cops (rubocop-erb): rbcop honors its
/// default.yml (its `AllCops: Include` brings in the .erb files, its Lint/Syntax Exclude applies),
/// runs no cops on the files it brings in, names it on stderr, and under RBCOP_FALLBACK=1 hands
/// those files whole to RuboCop (#484).
#[cfg(unix)] // shell-script stub
#[test]
fn copless_plugin_files_go_to_rubocop() {
    let dir = project("copless");
    // Outside the project, so its lib/ is not inspected.
    let gems = dir.with_extension("gems");
    let _ = fs::remove_dir_all(&gems);
    let gem = gems.join("gems/rubocop-fakeerb-0.1.0");
    fs::create_dir_all(gems.join("specifications")).unwrap();
    fs::create_dir_all(gem.join("config")).unwrap();
    fs::create_dir_all(gem.join("lib/rubocop/fakeerb")).unwrap();
    fs::write(
        gems.join("specifications/rubocop-fakeerb-0.1.0.gemspec"),
        "Gem::Specification.new { |s| s.name = 'rubocop-fakeerb'; s.version = '0.1.0'; \
         s.metadata = { 'default_lint_roller_plugin' => 'RuboCop::Fakeerb::Plugin' } }\n",
    )
    .unwrap();
    fs::write(
        gem.join("config/default.yml"),
        "inherit_mode:\n  merge:\n    - Exclude\n    - Include\n\nAllCops:\n  Include:\n    - '**/*.erb'\n\n\
         Lint/Syntax:\n  Exclude:\n    - '**/*.erb'\n    - 'skip/*.rb'\n",
    )
    .unwrap();
    fs::write(gem.join("lib/rubocop-fakeerb.rb"), "").unwrap();
    fs::write(
        gem.join("lib/rubocop/fakeerb/plugin.rb"),
        "module RuboCop\n  module Fakeerb\n    class Plugin\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(dir.join(".rubocop.yml"), "plugins:\n  - rubocop-fakeerb\nAllCops:\n  NewCops: enable\n").unwrap();
    fs::remove_file(dir.join("a.rb")).unwrap();
    fs::remove_file(dir.join("no_foo.rb")).unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nx = 1\n").unwrap();
    fs::write(dir.join("v.erb"), "<p><%= foo(1,2) %></p>\nhello world\n").unwrap();
    fs::create_dir_all(dir.join("skip")).unwrap();
    fs::write(dir.join("skip/bad.rb"), "def (\n").unwrap();
    // A stand-in RuboCop: records how it was run and reports one offense on the last file.
    let child = dir.join("child.sh");
    fs::write(
        &child,
        "#!/bin/sh\necho \"$RBCOP_FALLBACK_SYNTAX $*\" >> \"$(dirname \"$0\")/child.log\"\n\
         while [ $# -gt 0 ]; do [ \"$1\" = --out ] && o=$2; f=$1; shift; done\n\
         printf '%s\\t3\\t4\\tconvention\\t0\\t0\\t0\\tFake/Cop\\tFrom RuboCop.\\t0\\t\\nrbcop-fallback-done\\n' \"$f\" > \"$o\"\n",
    )
    .unwrap();
    Command::new("chmod").arg("755").arg(&child).status().unwrap();
    let run = |fallback: bool| {
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("GEM_PATH", &gems).env("RBCOP_RUBOCOP", &child);
        if fallback {
            cmd.env("RBCOP_FALLBACK", "1");
        }
        cmd.args(["-f", "e"]).current_dir(&dir).output().unwrap()
    };
    let out = run(false);
    // Without a ruby on PATH the gem cannot be found.
    if !text(&out.stderr).contains("cannot run ruby") {
        assert_eq!(
            text(&out.stderr),
            "rbcop: not running the Ruby code of plugin rubocop-fakeerb; set RBCOP_FALLBACK=1 to run them with \
             RuboCop\n"
        );
        // b.rb's offenses only: v.erb runs no cops, skip/bad.rb's Lint/Syntax is excluded.
        let stdout = text(&out.stdout);
        assert!(stdout.contains("b.rb:3:1"), "{stdout}");
        assert!(!stdout.contains("v.erb") && !stdout.contains("bad.rb"), "{stdout}");
        let out = run(true);
        assert_eq!(text(&out.stderr), "");
        let stdout = text(&out.stdout);
        assert!(stdout.contains("v.erb:1:4: C: Fake/Cop: From RuboCop."), "{stdout}");
        // One child, for v.erb alone, with every cop (no --except) and Lint/Syntax kept.
        let log = fs::read_to_string(dir.join("child.log")).unwrap();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.starts_with("1 ") && !log.contains("--except") && log.trim_end().ends_with("v.erb"), "{log}");
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&gems);
}

#[test]
fn fallback_autocorrect_matches_rubocop() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let ours = project("ac-ours");
    let theirs = project("ac-theirs");
    let a = rbcop(&ours, true, &["-A", "-f", "e"]);
    let b = rubocop(&theirs, &["--cache", "false", "-A", "-f", "e"]);
    let rel = |s: String, d: &Path| s.replace(&rbcop::config::ruby_path(d), "DIR");
    assert_eq!(rel(text(&a.stdout), &ours), rel(text(&b.stdout), &theirs));
    for f in ["a.rb", "b.rb"] {
        assert_eq!(fs::read_to_string(ours.join(f)).unwrap(), fs::read_to_string(theirs.join(f)).unwrap(), "{f}");
    }
    let _ = fs::remove_dir_all(&ours);
    let _ = fs::remove_dir_all(&theirs);
}

/// Deliberate difference: the RuboCop child does not correct a file that resolves outside the
/// project either; it is reported as without -a/-A. RuboCop writes through the symlink.
#[cfg(unix)] // symlinks
#[test]
fn fallback_autocorrect_stays_inside_the_project() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    const OUTSIDE: &str = "# frozen_string_literal: true\n\nfoo(9)\n";
    for args in [&["-A", "-f", "e"][..], &["-A", "-F", "--fail-level", "F", "-f", "e"]] {
        let dir = project("symlink");
        let away = dir.with_extension("away");
        let _ = fs::remove_dir_all(&away);
        fs::create_dir_all(&away).unwrap();
        fs::write(away.join("file.rb"), OUTSIDE).unwrap();
        fs::write(away.join("in_dir.rb"), OUTSIDE).unwrap();
        std::os::unix::fs::symlink(away.join("file.rb"), dir.join("link.rb")).unwrap();
        std::os::unix::fs::symlink(&away, dir.join("linked")).unwrap();
        let out = rbcop(&dir, true, args);
        let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
        for f in ["file.rb", "in_dir.rb"] {
            assert_eq!(fs::read_to_string(away.join(f)).unwrap(), OUTSIDE, "{args:?} {f}: {stdout}{stderr}");
        }
        assert!(fs::read_to_string(dir.join("b.rb")).unwrap().contains("bar(3)"), "{args:?}: {stdout}{stderr}");
        for f in ["link.rb", "linked/in_dir.rb"] {
            assert!(stdout.contains(&format!("{f}:3:1: C: [Correctable] Custom/NoFoo")), "{args:?}: {stdout}{stderr}");
            assert!(stderr.contains(&format!("rbcop: not autocorrecting {f}: it resolves to ")), "{args:?}: {stderr}");
        }
        // A file named on the command line may be written, wherever it is.
        let out = rbcop(&dir, true, &["-A", "link.rb"]);
        let now = fs::read_to_string(away.join("file.rb")).unwrap();
        assert!(now.contains("bar(9)"), "{now}{}{}", text(&out.stdout), text(&out.stderr));
        let _ = fs::remove_dir_all(&away);
    }
}

const MISSING: &str = "rbcop: RuboCop runs them when one is found: add the rubocop gem to the bundle, put rubocop \
                       on PATH, or set RBCOP_RUBOCOP\n";

/// #287: without RBCOP_FALLBACK the fallback runs whenever a RuboCop is found (`bundle exec rubocop`
/// when the bundle locks the gem, else `rubocop` on PATH), and `-r`, `--plugin` and custom formatter
/// classes hand the whole run to it. With none found, or under RBCOP_FALLBACK=0, rbcop skips or
/// refuses as before.
#[cfg(unix)] // shell-script stub
#[test]
fn fallback_is_the_default() {
    let dir = project("default");
    // Each run starts RuboCop: none reuses the child's cached offenses (#805).
    fs::write(dir.join(".rubocop.yml"), format!("{CONFIG}  UseCache: false\n")).unwrap();
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let run = |env: &[(&str, &str)], args: &[&str]| {
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env_remove("RBCOP_FALLBACK").env("HOME", &dir).env("PATH", &bin);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.args(args).current_dir(&dir).output().unwrap()
    };
    let notice = "rbcop: not running cops from Ruby code the config requires; set RBCOP_FALLBACK=1 to run them \
                  with RuboCop\n";
    // No RuboCop: nothing on PATH, no Gemfile.lock.
    let out = run(&[], &["-f", "e"]);
    assert_eq!(text(&out.stderr), format!("{notice}{MISSING}"));
    assert_eq!(text(&run(&[("RBCOP_FALLBACK", "0")], &["-f", "e"]).stderr), notice);
    for (args, refusal) in [
        (&["-r", "./no_foo.rb", "-f", "e"][..], "--require loads Ruby code, which rbcop cannot run"),
        (&["--plugin", "rubocop-sorbet"], "--plugin loads Ruby code, which rbcop cannot run"),
        (&["-f", "MyFormatter"], "custom formatter classes are not supported by rbcop: MyFormatter"),
    ] {
        let out = run(&[], args);
        assert_eq!(text(&out.stderr), format!("rbcop: {refusal}\n{MISSING}"), "{args:?}");
        assert_eq!(out.status.code(), Some(2));
        let out = run(&[("RBCOP_FALLBACK", "0")], args);
        assert_eq!(text(&out.stderr), format!("rbcop: {refusal}\n"), "{args:?}");
    }
    // A bundle that locks rubocop, and a stand-in `bundle` that records how it was run.
    fs::write(dir.join("Gemfile.lock"), "GEM\n  specs:\n    rubocop (1.93.0)\n").unwrap();
    // What a cop prints itself passes through to stdout.
    fs::write(
        bin.join("bundle"),
        "#!/bin/sh\necho \"$*\" >> \"${0%/*}/log\"\necho from-a-cop\no=/dev/null\n\
         while [ $# -gt 0 ]; do [ \"$1\" = --out ] && o=$2; shift; done\necho rbcop-fallback-done > \"$o\"\n",
    )
    .unwrap();
    Command::new("chmod").arg("755").arg(bin.join("bundle")).status().unwrap();
    // Each run names the RuboCop it starts on stderr (stdout stays RuboCop's).
    let running =
        |what: &str| format!("rbcop: running bundle exec rubocop for {what}; set RBCOP_FALLBACK=0 to skip RuboCop\n");
    let out = run(&[], &["-f", "e"]);
    assert_eq!(text(&out.stderr), running("cops from Ruby code the config requires"));
    assert!(text(&out.stdout).starts_with("from-a-cop\n"), "{}", text(&out.stdout));
    let out = run(&[], &["-r", "./no_foo.rb", "-f", "e", "a.rb"]);
    assert_eq!(
        (text(&out.stderr), out.status.code()),
        (running("the whole run (--require loads Ruby code, which rbcop cannot run)"), Some(0))
    );
    let log = fs::read_to_string(bin.join("log")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines[0].starts_with("exec rubocop --cache false --require ") && lines[0].contains("--except"), "{log}");
    assert_eq!(lines[1..], ["exec rubocop -r ./no_foo.rb -f e a.rb"], "{log}");
    // An editor or server context (the server options, --lsp, --mcp) runs no RuboCop on its own.
    let out = run(&[], &["--server", "-f", "e"]);
    assert_eq!(text(&out.stderr), notice);
    let refused = "rbcop: --require loads Ruby code, which rbcop cannot run\n";
    // The language server lints the project natively and starts no RuboCop unasked.
    let mut lsp = Vec::new();
    for m in [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"capabilities":{}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#.to_string(),
        format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"file://{}/a.rb","languageId":"ruby","version":1,"text":"foo(1)\n"}}}}}}"#,
            rbcop::config::ruby_path(&dir)
        ),
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"exit"}"#.to_string(),
    ] {
        lsp.extend(format!("Content-Length: {}\r\n\r\n{m}", m.len()).into_bytes());
    }
    let mut child = command(env!("CARGO_BIN_EXE_rbcop"))
        .env_remove("RBCOP_FALLBACK")
        .env("HOME", &dir)
        .env("PATH", &bin)
        .arg("--lsp")
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let _ = std::io::Write::write_all(&mut child.stdin.take().unwrap(), &lsp);
    let out = child.wait_with_output().unwrap();
    assert!(text(&out.stdout).contains("publishDiagnostics"), "{}", text(&out.stdout));
    assert!(!text(&out.stderr).contains("rbcop: running"), "{}", text(&out.stderr));
    // So does the MCP server, for both tools.
    let logged = fs::read_to_string(bin.join("log")).unwrap();
    let mcp = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"rubocop_inspection\",\
               \"arguments\":{\"path\":\"a.rb\"}}}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":\
               {\"name\":\"rubocop_autocorrection\",\"arguments\":{\"source_code\":\"foo(1)\\n\",\"safety\":true}}}\n";
    let mut child = command(env!("CARGO_BIN_EXE_rbcop"))
        .env_remove("RBCOP_FALLBACK")
        .env("HOME", &dir)
        .env("PATH", &bin)
        .arg("--mcp")
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let _ = std::io::Write::write_all(&mut child.stdin.take().unwrap(), mcp.as_bytes());
    let out = child.wait_with_output().unwrap();
    assert_eq!(text(&out.stdout).matches("\"isError\":false").count(), 2, "{}", text(&out.stdout));
    assert!(!text(&out.stderr).contains("rbcop: running"), "{}", text(&out.stderr));
    assert_eq!(fs::read_to_string(bin.join("log")).unwrap(), logged);
    let out = run(&[], &["--mcp", "-r", "./no_foo.rb"]);
    assert_eq!((text(&out.stderr), out.status.code()), (refused.to_string(), Some(2)));
    // Options parse to the end, abbreviated too: `-r` with `--ls` (--lsp) is not handed to RuboCop.
    for args in [&["-r", "./no_foo.rb", "--ls"][..], &["--lsp", "-r", "./no_foo.rb"]] {
        let out = run(&[], args);
        assert_eq!((text(&out.stderr), out.status.code()), (refused.to_string(), Some(2)), "{args:?}");
    }
    for (env, args) in [
        (&[("RUBOCOP_OPTS", "--lsp")][..], &["-r", "./no_foo.rb"][..]),
        (&[], &["--server", "-r", "./no_foo.rb", "-f", "e"]),
        // Abbreviated, and from RUBOCOP_OPTS.
        (&[], &["-r", "./no_foo.rb", "--editor-m", "-f", "e"]),
        (&[("RUBOCOP_OPTS", "--server")], &["-r", "./no_foo.rb", "-f", "e"]),
        (&[("RUBOCOP_OPTS", "--editor-mode")], &["-r", "./no_foo.rb", "-f", "e"]),
        (&[], &["-r", "./no_foo.rb", "--stdin", "a.rb"]),
    ] {
        let out = run(env, args);
        assert_eq!((text(&out.stderr), out.status.code()), (refused.to_string(), Some(2)), "{env:?} {args:?}");
    }
    let out = run(&[("RUBOCOP_OPTS", "--editor-mode")], &["-f", "e"]);
    assert_eq!(text(&out.stderr), notice);
    assert_eq!(fs::read_to_string(bin.join("log")).unwrap(), log);
    // RBCOP_FALLBACK=1 runs it there too, and asked for, is not announced.
    let out = run(&[("RBCOP_FALLBACK", "1")], &["--server", "-f", "e"]);
    assert_eq!(text(&out.stderr), "");
    assert_eq!(fs::read_to_string(bin.join("log")).unwrap().lines().count(), 3);
    // A RuboCop that exits 1 without running (an rbenv shim missing the project's Ruby) is an error.
    fs::write(dir.join("bin/bundle"), "#!/bin/sh\nexit 1\n").unwrap();
    let out = run(&[], &["-f", "e"]);
    assert!(text(&out.stderr).contains("set RBCOP_FALLBACK=0 to skip"), "{}", text(&out.stderr));
    assert_eq!(out.status.code(), Some(2));
    let _ = fs::remove_dir_all(&dir);
}

/// #287 with a live RuboCop on PATH: the default run, `-r` of a custom cop and a custom formatter
/// class print what RuboCop prints.
#[test]
fn default_fallback_matches_rubocop() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("default-live");
    fs::write(
        dir.join("my_formatter.rb"),
        "class MyFormatter < RuboCop::Formatter::BaseFormatter\n  def file_finished(file, offenses)\n    \
         offenses.each { |o| output.puts \"#{File.basename(file)} #{o.cop_name}\" }\n  end\nend\n",
    )
    .unwrap();
    let check = |args: &[&str]| {
        let mut ours = command(env!("CARGO_BIN_EXE_rbcop"));
        ours.env_remove("RBCOP_FALLBACK").env("HOME", &dir);
        let ours = ours.args(args).current_dir(&dir).output().unwrap();
        let theirs = rubocop(&dir, args);
        assert_eq!(text(&ours.stdout), text(&theirs.stdout), "{args:?}");
        // rbcop's own first line names the RuboCop it runs.
        let stderr = text(&ours.stderr);
        let (first, rest) = stderr.split_once('\n').unwrap();
        assert!(first.starts_with("rbcop: running rubocop for "), "{stderr}");
        assert_eq!(rest, text(&theirs.stderr), "{args:?}");
        assert_eq!(ours.status.code(), theirs.status.code(), "{args:?}");
        assert!(!theirs.stdout.is_empty());
    };
    check(&["--cache", "false", "-f", "e"]);
    fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: enable\n  SuggestExtensions: false\n").unwrap();
    check(&["--cache", "false", "-r", "./no_foo.rb", "-f", "e"]);
    check(&["--cache", "false", "-r", "./no_foo.rb", "-r", "./my_formatter.rb", "-f", "MyFormatter"]);
    let _ = fs::remove_dir_all(&dir);
}

/// What a `require:`d file prints while it loads reaches stderr as from RuboCop: Ruby's warnings
/// when it redefines a cop's constant, though the child hides its config output (#804).
#[test]
fn required_code_warnings_reach_stderr() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("warn");
    let config = "require:\n  - ./msg_cop.rb\nAllCops:\n  DisabledByDefault: true\n  NewCops: disable\n  \
                  SuggestExtensions: false\n  TargetRubyVersion: 3.4\nStyle/OneClassPerFile:\n  Enabled: true\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nclass A; end\nclass B; end\n").unwrap();
    let cop = "class RuboCop::Cop::Style::OneClassPerFile < RuboCop::Cop::Base\n  MSG = 'Changed.'\nend\n";
    fs::write(dir.join("msg_cop.rb"), cop).unwrap();
    same(&dir, &[], &["-f", "e", "a.rb"]);
    let _ = fs::remove_dir_all(&dir);
}

/// A `require:`d local file that defines or reopens the class of a cop rbcop implements changes
/// that cop in RuboCop: rbcop leaves it to RuboCop as required code, and under RBCOP_FALLBACK=0
/// neither runs its own port nor judges a directive naming it redundant (#801).
#[test]
fn required_code_reopening_a_builtin_cop_goes_to_rubocop() {
    let dir = project("reopen");
    let config = "require:\n  - ./quiet_cop.rb\nAllCops:\n  DisabledByDefault: true\n  NewCops: disable\n  \
                  SuggestExtensions: false\n  TargetRubyVersion: 3.4\nStyle/OneClassPerFile:\n  Enabled: true\n\
                  Lint/RedundantCopDisableDirective:\n  Enabled: true\n";
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nclass A; end\nclass B; end\n").unwrap();
    fs::write(
        dir.join("b.rb"),
        "# frozen_string_literal: true\n\nclass C; end\nclass D; end # rubocop:disable Style/OneClassPerFile\n",
    )
    .unwrap();
    let patch = "  private\n\n  def allowed_class?(_node) = true\nend\n";
    let forms = [
        // Compact, as a new cop would be declared.
        format!("class RuboCop::Cop::Style::OneClassPerFile < RuboCop::Cop::Base\n{patch}"),
        // Nested modules.
        "module RuboCop\n  module Cop\n    module Style\n      class OneClassPerFile < Base\n        private\n\n        \
         def allowed_class?(_node) = true\n      end\n    end\n  end\nend\n"
            .to_string(),
        // Reopened without a superclass.
        format!("class RuboCop::Cop::Style::OneClassPerFile\n{patch}"),
    ];
    for form in &forms {
        fs::write(dir.join("quiet_cop.rb"), form).unwrap();
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        let out =
            cmd.env("HOME", &dir).env("RBCOP_FALLBACK", "0").args(["-f", "e"]).current_dir(&dir).output().unwrap();
        assert_eq!(text(&out.stdout), "", "{form}");
        assert_eq!(
            text(&out.stderr),
            "rbcop: not running cops from Ruby code the config requires; set RBCOP_FALLBACK=1 to run them with \
             RuboCop\n",
            "{form}"
        );
        assert_eq!(out.status.code(), Some(0), "{form}");
        // RuboCop judges b.rb's directive redundant: the deliberate difference above.
        if have_rubocop() {
            same(&dir, &[], &["-f", "e", "a.rb"]);
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A directive naming a custom department is kept while an enabled cop of the department may have
/// offenses there, also when the config turns another cop of it off (#905). With all of them off
/// it is redundant (#813).
#[test]
fn custom_department_directive_is_kept_for_its_enabled_cops() {
    let dir = project("department");
    let cops = "module RuboCop\n  module Cop\n    module Acme\n      class NoSleep < Base\n        MSG = 'no sleep'\n\n        \
                def on_send(node)\n          add_offense(node) if node.method?(:sleep)\n        end\n      end\n\n      \
                class CommentLength < Base\n      end\n    end\n  end\nend\n";
    fs::write(dir.join("acme.rb"), cops).unwrap();
    let config = |on: bool| {
        let yaml = format!(
            "require:\n  - ./acme.rb\nAllCops:\n  DisabledByDefault: true\n  NewCops: disable\n  \
             SuggestExtensions: false\n  TargetRubyVersion: 3.4\nAcme/NoSleep:\n  Enabled: {on}\n\
             Lint/RedundantCopDisableDirective:\n  Enabled: true\n"
        );
        fs::write(dir.join(".rubocop.yml"), yaml).unwrap();
    };
    // The second disable of the block form starts where the first one's range ends.
    let sources = [
        "sleep 1 # rubocop:disable Acme\n",
        "# rubocop:disable Acme\nsleep 1\n# rubocop:enable Acme\n",
        "# rubocop:disable Acme/NoSleep\nsleep 1\n# rubocop:disable Acme\nsleep 2\n# rubocop:enable Acme\n",
    ];
    for source in sources {
        config(true);
        fs::write(dir.join("a.rb"), source).unwrap();
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        cmd.env("HOME", &dir).env("RBCOP_FALLBACK", "0").args(["-a", "-f", "e", "a.rb"]);
        let out = cmd.current_dir(&dir).output().unwrap();
        assert_eq!(text(&out.stdout), "", "{source}");
        assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), source);
        if have_rubocop() {
            same(&dir, &[], &["-f", "e", "a.rb"]);
            config(false);
            same(&dir, &[], &["-f", "e", "a.rb"]);
        }
    }
    config(false);
    fs::write(dir.join("a.rb"), sources[0]).unwrap();
    let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
    cmd.env("HOME", &dir).env("RBCOP_FALLBACK", "0").args(["-f", "e", "a.rb"]);
    let out = text(&cmd.current_dir(&dir).output().unwrap().stdout);
    assert!(out.contains("Unnecessary disabling of `Acme` department."), "{out}");
}

const NO_BAR: &str = "module CustomCops\n  class NoBar < RuboCop::Cop::Base\n    def on_send(node)\n      \
                      add_offense(node, message: 'bar') if node.method?(:bar)\n    end\n  end\nend\n";
const BOTH: &str = "require:\n  - ./no_foo.rb\n  - ./no_bar.rb\nAllCops:\n  DisabledByDefault: true\n  \
                    SuggestExtensions: false\n";

/// The RuboCop child parses only the files one of its cops may inspect (enabled, Include/Exclude,
/// or opted in by a directive), which is most of its time saved (#805); the output is RuboCop's
/// either way. A cop class outside RuboCop::Cop is named as Badge.for names it (`CustomCops/NoBar`).
#[test]
fn fallback_file_selection_matches_rubocop() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("files");
    fs::write(dir.join("c.rb"), "# rubocop:enable Custom/NoFoo\nfoo\n").unwrap();
    for config in [
        "",
        "Custom/NoFoo:\n  Include:\n    - b.rb\n",
        "Custom:\n  Exclude:\n    - b.rb\n",
        "Custom/NoFoo:\n  Enabled: false\n",
    ] {
        fs::write(dir.join(".rubocop.yml"), format!("{CONFIG}{config}")).unwrap();
        same(&dir, &[], &["-f", "e", "a.rb", "b.rb", "c.rb"]);
        same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb", "c.rb"]);
        same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb", "c.rb"]);
    }
    fs::write(dir.join("no_bar.rb"), NO_BAR).unwrap();
    fs::write(dir.join("c.rb"), "# rubocop:enable CustomCops/NoBar\nbar\n").unwrap();
    fs::write(dir.join(".rubocop.yml"), BOTH).unwrap();
    for args in [&["-f", "e", "a.rb", "c.rb"][..], &["-f", "e", "--only", "CustomCops/NoBar", "a.rb", "c.rb"]] {
        same(&dir, &[], args);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// The child's offenses are kept in the result cache (#805): a warm run starts RuboCop (it loads
/// the required code every run) but it skips the files rbcop has offenses for; a changed file, a
/// changed loaded Ruby file, or a file a cop raised an error or a warning on is inspected again.
#[cfg(unix)] // shell-script stub
#[test]
fn fallback_results_are_cached() {
    let dir = project("cached");
    let rc = dir.join("rc");
    // A stand-in RuboCop that takes rbcop's handshake (no_foo.rb is what it loaded), logs the
    // files it inspects, reports one offense in a.rb, marks b.rb uncached while `warn` exists, and
    // writes to stderr while `noisy` exists.
    fs::write(
        &rc,
        "#!/bin/sh\no=/dev/null\nwhile [ $# -gt 0 ]; do case $1 in --out) o=$2; shift;; --) shift; break;; esac; \
         shift; done\nd=${0%/*}\nskip=\nif [ -n \"$RBCOP_FALLBACK_HANDSHAKE\" ]; then\n  \
         printf '%s\\n' \"$d/no_foo.rb\" > \"$RBCOP_FALLBACK_HANDSHAKE/loaded\"\n  \
         for f; do printf '%s\\t\\n' \"$f\"; done > \"$RBCOP_FALLBACK_HANDSHAKE/checksums\"\n  \
         printf '\\036rbcop-fallback-loaded\\n' >&2\n  skip=$(cat <&3)\nfi\n: > \"$o\"\nfor f; do\n  \
         case \"\n$skip\n\" in *\"\n$f\n\"*) continue;; esac\n  printf '%s ' \"${f##*/}\" >> \"$d/log\"\n  \
         case $f in */a.rb) printf '%s\\t2\\t5\\tconvention\\t0\\t0\\t0\\tCustom/NoFoo\\tAvoid.\\t0\\t\\n' \"$f\" >> \
         \"$o\";; */b.rb) [ -e \"$d/warn\" ] && printf 'rbcop-fallback-uncached\\t%s\\n' \"$f\" >> \"$o\";; esac\n\
         done\necho >> \"$d/log\"\n[ -e \"$d/noisy\" ] && echo 'warning: loud' >&2\necho rbcop-fallback-done >> \"$o\"\n",
    )
    .unwrap();
    Command::new("chmod").arg("755").arg(&rc).status().unwrap();
    let run = || {
        let _ = fs::remove_file(dir.join("log"));
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        let out = cmd
            .env("HOME", &dir)
            .env("RBCOP_FALLBACK", "1")
            .env("RBCOP_RUBOCOP", &rc)
            .env("RUBOCOP_CACHE_ROOT", dir.join("cache"))
            .args(["-f", "e", "a.rb", "b.rb"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(text(&out.stdout).contains("a.rb:1:3: C: Custom/NoFoo: Avoid."), "{}", text(&out.stdout));
        fs::write(dir.join("stderr"), &out.stderr).unwrap();
        fs::read_to_string(dir.join("log")).unwrap_or_default()
    };
    assert_eq!(run(), "a.rb b.rb \n");
    assert_eq!(run(), "\n");
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo(4)\n").unwrap();
    assert_eq!(run(), "b.rb \n");
    assert_eq!(run(), "\n");
    // A loaded file's contents, also edited to the same size.
    fs::write(dir.join("no_foo.rb"), COP.replace("foo", "fox")).unwrap();
    assert_eq!(run(), "a.rb b.rb \n");
    assert_eq!(run(), "\n");
    fs::write(dir.join("warn"), "").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo(5)\n").unwrap();
    assert_eq!(run(), "b.rb \n");
    assert_eq!(run(), "b.rb \n");
    fs::remove_file(dir.join("warn")).unwrap();
    // What it writes to stderr (but the handshake's line) comes on every run, cached or not.
    fs::write(dir.join("noisy"), "").unwrap();
    for log in ["b.rb \n", "\n"] {
        assert_eq!(run(), log);
        assert_eq!(fs::read_to_string(dir.join("stderr")).unwrap(), "warning: loud\n");
    }
    let _ = fs::remove_dir_all(&dir);
}

const FOO_COP: &str = "  def on_send(node)\n    add_offense(node, message: 'foo') if node.method?(:foo)\n  end\nend\n";
const REQUIRE_ONLY: &str = "AllCops:\n  NewCops: disable\n  SuggestExtensions: false\n";

/// #805 review F1: a cop class rbcop cannot read in the required code (top level, `Class.new`)
/// keeps every file, though another cop class there is read and restricts its own.
#[test]
fn unread_cop_classes_get_every_file() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("unread");
    fs::write(
        dir.join(".rubocop.yml"),
        format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}CustomCops/NoBar:\n  Include:\n    - b.rb\n"),
    )
    .unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nbar\nfoo\n").unwrap();
    for unread in [
        format!("class NoFoo < RuboCop::Cop::Base\n{FOO_COP}"),
        format!("module Other\nend\nOther::NoFoo = Class.new(RuboCop::Cop::Base) do\n{FOO_COP}"),
    ] {
        fs::write(dir.join("cops.rb"), format!("{NO_BAR}\n{unread}")).unwrap();
        same(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
        same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
        same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review F2: a file the required code loads through $LOAD_PATH is part of what a warm run's
/// cached offenses depend on.
#[test]
fn cached_fallback_offenses_follow_loaded_files() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("loaded");
    fs::create_dir_all(dir.join("tools/rubocop/lib/acme")).unwrap();
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./tools/rubocop/loader.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(
        dir.join("tools/rubocop/loader.rb"),
        "$LOAD_PATH.unshift(File.expand_path('lib', __dir__))\nrequire 'acme/messages'\nmodule RuboCop\n  \
         module Cop\n    module Custom\n      class NoFoo < Base\n        def on_send(node)\n          \
         add_offense(node, message: Acme::MSG) if node.method?(:foo)\n        end\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    let messages = dir.join("tools/rubocop/lib/acme/messages.rb");
    fs::write(&messages, "module Acme\n  MSG = 'old message'\nend\n").unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    for _ in 0..2 {
        same_cached(&dir, &[], &["-f", "e", "a.rb"]);
    }
    fs::write(&messages, "module Acme\n  MSG = 'new message'\nend\n").unwrap();
    same_cached(&dir, &[], &["-f", "e", "a.rb"]);
    let _ = fs::remove_dir_all(&dir);
}

/// A cop with an external dependency (Base#external_dependency_checksum): the words of banned.txt,
/// no checksum (nil) when that is empty, and an error when it asks for one. Custom/Log, which has
/// none, logs the files inspected.
#[cfg(unix)]
const DEPENDENT: &str = r##"require 'digest'
module RuboCop
  module Cop
    module Custom
      class Banned < Base
        def external_dependency_checksum
          text = File.read('banned.txt')
          raise 'no list' if text == 'raise'
          raise NotImplementedError, 'no list' if text == 'not implemented'

          Digest::SHA1.hexdigest(text) unless text.empty?
        end

        def on_send(node)
          add_offense(node, message: 'banned') if File.read('banned.txt').split.include?(node.method_name.to_s)
        end
      end

      class Log < Base
        def on_new_investigation
          File.write('log', "#{File.basename(processed_source.file_path)}\n", mode: 'a')
        end
      end
    end
  end
end
"##;

/// A project with that cop, `files` (each calls foo and bar) and `config` after the require.
#[cfg(unix)]
fn dependent_project(name: &str, config: &str, files: &[&str]) -> Project {
    let dir = project(name);
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}{config}")).unwrap();
    fs::write(dir.join("cops.rb"), DEPENDENT).unwrap();
    fs::write(dir.join("banned.txt"), "foo\n").unwrap();
    for f in files {
        fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
        fs::write(dir.join(f), "# frozen_string_literal: true\n\nfoo\nbar\n").unwrap();
    }
    dir
}

/// The files the child inspects in an rbcop run, whose output is then RuboCop's (without a cache:
/// what a cached run must still report).
#[cfg(unix)]
fn inspected(dir: &Path, args: &[&str]) -> String {
    let _ = fs::remove_file(dir.join("log"));
    let ours = rbcop(dir, true, args);
    let log = fs::read_to_string(dir.join("log")).unwrap_or_default();
    let theirs = rubocop(dir, &[&["--cache", "false"], args].concat());
    assert_eq!(text(&ours.stdout), text(&theirs.stdout), "{args:?}");
    assert_eq!(text(&ours.stderr), text(&theirs.stderr), "{args:?}");
    assert_eq!(ours.status.code(), theirs.status.code(), "{args:?}");
    let mut files: Vec<&str> = log.lines().collect();
    files.sort_unstable();
    files.join(" ")
}

/// #1001: the checksum of a fallback cop's external dependency is part of the cache key, as in
/// ResultCache#context_checksum: a warm run inspects nothing until it changes. A nil one counts as
/// none, as there. In parallel workers, in one process and for one file.
#[cfg(unix)] // no result cache for the fallback on Windows
#[test]
fn external_dependencies_are_part_of_the_cache_key() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = dependent_project("external", "", &["a.rb", "b.rb"]);
    let runs: [(&[&str], &str); 3] = [
        (&["-f", "e", "a.rb", "b.rb"], "a.rb b.rb"),
        (&["--no-parallel", "-f", "e", "a.rb", "b.rb"], "a.rb b.rb"),
        (&["-f", "e", "a.rb"], "a.rb"),
    ];
    for (args, all) in runs {
        let _ = fs::remove_dir_all(dir.join(".cache"));
        // (banned.txt, whether its content is new to the cache)
        let steps = [("foo\n", true), ("bar\n", true), ("foo\n", false), ("", true), ("foo bar\n", true)];
        for (banned, new) in steps.into_iter().take(if args == runs[0].0 { 5 } else { 2 }) {
            fs::write(dir.join("banned.txt"), banned).unwrap();
            assert_eq!(inspected(&dir, args), if new { all } else { "" }, "{args:?} {banned:?}");
            assert_eq!(inspected(&dir, args), "", "{args:?} {banned:?}, warm");
            same_cached(&dir, &[], args);
        }
    }
}

/// #1001: each file is keyed on the cops of its own config's team, also those a directory's
/// config requires, and only on the cops that --only and --except leave.
#[cfg(unix)] // no result cache for the fallback on Windows
#[test]
fn external_dependencies_are_per_config() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = dependent_project("external-dirs", "", &["a.rb", "off/b.rb", "own/c.rb"]);
    fs::write(dir.join("off/.rubocop.yml"), "inherit_from: ../.rubocop.yml\nCustom/Banned:\n  Enabled: false\n")
        .unwrap();
    fs::write(
        dir.join("own/.rubocop.yml"),
        "inherit_from: ../.rubocop.yml\nrequire: ./own.rb\nCustom/Banned:\n  Enabled: false\n",
    )
    .unwrap();
    let own = "class RuboCop::Cop::Custom::Own < RuboCop::Cop::Base\n  def external_dependency_checksum = \
               File.read('own.txt')\n\n  def on_send(node)\n    add_offense(node, message: 'own') if \
               node.method?(File.read('own.txt').to_sym)\n  end\nend\n";
    fs::write(dir.join("own/own.rb"), own).unwrap();
    let files = ["a.rb", "off/b.rb", "own/c.rb"];
    for parallel in [&[][..], &["--no-parallel"]] {
        let _ = fs::remove_dir_all(dir.join(".cache"));
        fs::write(dir.join("banned.txt"), "foo\n").unwrap();
        fs::write(dir.join("own.txt"), "foo").unwrap();
        fs::write(dir.join("own/own.rb"), own).unwrap();
        let run = |extra: &[&str]| inspected(&dir, &[parallel, &["-f", "e"], extra, &files].concat());
        let without: [&[&str]; 2] = [&["--only", "Custom/Log"], &["--except", "Custom/Banned"]];
        let with: &[&str] = &["--only", "Custom/Banned,Custom/Log"];
        for extra in [&[][..], without[0], without[1], with] {
            assert_eq!(run(extra), "a.rb b.rb c.rb", "{extra:?}");
            assert_eq!(run(extra), "", "{extra:?}");
        }
        fs::write(dir.join("banned.txt"), "bar\n").unwrap();
        assert_eq!(run(&[]), "a.rb");
        // --only enables it in every directory (Registry#enabled_cop_name?).
        assert_eq!(run(with), "a.rb b.rb c.rb");
        for extra in without {
            assert_eq!(run(extra), "", "{extra:?}");
        }
        fs::write(dir.join("own.txt"), "bar").unwrap();
        assert_eq!(run(&[]), "c.rb");
        assert_eq!(run(without[0]), "");
        // The Ruby file only that directory's config requires.
        fs::write(dir.join("own/own.rb"), own.replace("'own'", "'changed'")).unwrap();
        assert!(run(&[]).contains("c.rb"));
        assert_eq!(run(&[]), "");
    }
}

/// --except naming a custom cop keeps the child from running it, as does its department; so does
/// one naming a cop rbcop implements whose class the required code patches.
#[test]
fn except_leaves_custom_cops_out() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("except");
    let patch = "RuboCop::Cop::Style::StringLiterals.prepend(Module.new { def on_str(node) = add_offense(node, \
                 message: 'patched') })\n";
    fs::write(dir.join("no_foo.rb"), format!("{COP}{patch}")).unwrap();
    for except in ["Custom/NoFoo", "Custom", "Style/StringLiterals", "Custom/NoFoo,Style/StringLiterals"] {
        same(&dir, &[], &["-f", "e", "--except", except, "a.rb", "b.rb"]);
    }
    assert!(text(&rubocop(&dir, &["-f", "e", "a.rb"]).stdout).contains("patched"));
}

/// #1001: a checksum that raises ends the run, as RuboCop's with its cache on, and nothing is
/// kept: not the files that were not inspected either.
#[cfg(unix)] // no result cache for the fallback on Windows
#[test]
fn a_raising_checksum_caches_nothing() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = dependent_project("external-raise", "", &["a.rb", "off/b.rb"]);
    fs::write(dir.join("off/.rubocop.yml"), "inherit_from: ../.rubocop.yml\nCustom/Banned:\n  Enabled: false\n")
        .unwrap();
    for args in [&["-f", "e", "a.rb", "off/b.rb"][..], &["--no-parallel", "-f", "e", "a.rb", "off/b.rb"]] {
        // RuboCop rescues a StandardError (exit 2) and no NotImplementedError (Ruby exits 1, as
        // for offenses): rbcop says that its child failed either way.
        for (banned, status) in [("raise", 2), ("not implemented", 1)] {
            let _ = fs::remove_dir_all(dir.join(".cache"));
            fs::write(dir.join("banned.txt"), banned).unwrap();
            for _ in 0..2 {
                let (ours, theirs) = (rbcop(&dir, true, args), rubocop(&dir, args));
                assert_eq!(theirs.status.code(), Some(status), "{}", text(&theirs.stderr));
                assert_eq!(ours.status.code(), Some(2), "{args:?} {banned}: {}", text(&ours.stderr));
                for stderr in [text(&ours.stderr), text(&theirs.stderr)] {
                    assert!(stderr.contains("no list"), "{args:?} {banned}: {stderr}");
                }
            }
            fs::write(dir.join("banned.txt"), "foo\n").unwrap();
            assert_eq!(inspected(&dir, args), "a.rb b.rb", "{args:?} {banned}");
            assert_eq!(inspected(&dir, args), "", "{args:?} {banned}");
        }
    }
}

/// #1001: a cop its config disables is not in the team whose checksum is the key, and a directive
/// that opts it in makes its offenses depend on it all the same (RuboCop's own cache then reports
/// old ones): such a file is inspected on every run.
#[cfg(unix)] // no result cache for the fallback on Windows
#[test]
fn opted_in_external_dependencies_are_not_cached() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let config = "Custom/Banned:\n  Enabled: false\n";
    let dir = dependent_project("external-opt-in", config, &["a.rb", "b.rb", "c.rb", "d.rb"]);
    let directive = |d: &str| format!("# frozen_string_literal: true\n\n# rubocop:{d}\nfoo\nbar\n");
    fs::write(dir.join("a.rb"), directive("enable Custom/Banned")).unwrap();
    fs::write(dir.join("b.rb"), directive("push +Custom")).unwrap();
    fs::write(dir.join("c.rb"), directive("disable Layout/LineLength")).unwrap();
    for args in [&["-f", "e", "--except", "Lint"][..], &["--no-parallel", "-f", "e", "--except", "Lint"]] {
        let _ = fs::remove_dir_all(dir.join(".cache"));
        let args = [args, &["a.rb", "b.rb", "c.rb", "d.rb"]].concat();
        fs::write(dir.join("banned.txt"), "foo\n").unwrap();
        assert_eq!(inspected(&dir, &args), "a.rb b.rb c.rb d.rb");
        fs::write(dir.join("banned.txt"), "bar\n").unwrap();
        assert_eq!(inspected(&dir, &args), "a.rb b.rb");
    }
}

/// #805 review F4: what the required code prints on stdout while it loads comes on every run,
/// warm too.
#[test]
fn required_code_output_comes_every_run() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("loud");
    let cop = format!(
        "module RuboCop\n  module Cop\n    module Custom\n      class NoFoo < Base\n{FOO_COP}    end\n  end\nend\n"
    );
    fs::write(dir.join("cops.rb"), format!("puts 'acme cops loaded'\n{cop}")).unwrap();
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    for _ in 0..2 {
        same_cached(&dir, &[], &["-f", "e", "a.rb"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review F5: what the required code prints on stderr while it loads, depending on anything
/// (an environment variable here), comes on a cached run with no file for its cops (#804).
#[test]
fn required_code_stderr_comes_without_files() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("stderr");
    let cop = format!(
        "module RuboCop\n  module Cop\n    module Custom\n      class NoFoo < Base\n{FOO_COP}    end\n  end\nend\n"
    );
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    fs::write(dir.join("cops.rb"), &cop).unwrap();
    fs::write(dir.join("consts.rb"), "warn 'acme cops: STRICT mode is deprecated' if ENV['ACME_STRICT']\n").unwrap();
    fs::write(
        dir.join(".rubocop.yml"),
        format!("require:\n  - ./consts.rb\n  - ./cops.rb\n{REQUIRE_ONLY}Custom/NoFoo:\n  Include:\n    - a.rb\n"),
    )
    .unwrap();
    same_cached(&dir, &[], &["-f", "e", "b.rb"]);
    same_cached(&dir, &[("ACME_STRICT", "1")], &["-f", "e", "b.rb"]);
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review N1: required code's load-time output comes once, though rbcop cannot read one of
/// the cop classes.
#[test]
fn child_output_comes_once() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("once");
    fs::write(
        dir.join(".rubocop.yml"),
        format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}CustomCops/NoBar:\n  Include:\n    - b.rb\n"),
    )
    .unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nbar\nfoo\n").unwrap();
    for unread in [
        format!("class NoFoo < RuboCop::Cop::Base\n{FOO_COP}"),
        format!("module Other\nend\nOther::NoFoo = Class.new(RuboCop::Cop::Base) do\n{FOO_COP}"),
    ] {
        fs::write(dir.join("cops.rb"), format!("puts 'acme banner'\nwarn 'acme warning'\n{NO_BAR}\n{unread}")).unwrap();
        same(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
        same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review N2: under -a the corrections of every fallback cop are reported, though rbcop
/// cannot read one of the cop classes.
#[test]
fn fallback_corrections_are_reported() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let cops = "module CustomCops\n  class NoBar < RuboCop::Cop::Base\n    extend RuboCop::Cop::AutoCorrector\n    \
                def on_send(node)\n      return unless node.method?(:bar)\n\n      add_offense(node, message: 'bar') \
                { |c| c.replace(node, 'baz') }\n    end\n  end\nend\n\nclass NoFoo < RuboCop::Cop::Base\n  extend \
                RuboCop::Cop::AutoCorrector\n  def on_send(node)\n    return unless node.method?(:foo)\n\n    \
                add_offense(node, message: 'foo') { |c| c.replace(node, 'qux') }\n  end\nend\n";
    let setup = |name: &str| {
        let dir = project(name);
        fs::write(
            dir.join(".rubocop.yml"),
            format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}CustomCops/NoBar:\n  Include:\n    - b.rb\n"),
        )
        .unwrap();
        fs::write(dir.join("cops.rb"), cops).unwrap();
        fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
        fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nbar\nfoo\n").unwrap();
        dir
    };
    let (ours, theirs) = (setup("correct-ours"), setup("correct-theirs"));
    let args = ["-f", "s", "-a", "a.rb", "b.rb"];
    let o = command(env!("CARGO_BIN_EXE_rbcop"))
        .env("HOME", &ours)
        .env("RBCOP_FALLBACK", "1")
        .args(args)
        .current_dir(&ours)
        .output()
        .unwrap();
    let t = command("rubocop").env("HOME", &theirs).args(args).current_dir(&theirs).output().unwrap();
    assert_eq!(text(&o.stdout), text(&t.stdout));
    assert_eq!(o.status.code(), t.status.code());
    for f in ["a.rb", "b.rb"] {
        assert_eq!(fs::read_to_string(ours.join(f)).unwrap(), fs::read_to_string(theirs.join(f)).unwrap(), "{f}");
    }
    let _ = fs::remove_dir_all(&ours);
    let _ = fs::remove_dir_all(&theirs);
}

/// #1007: cops whose corrections change a line's length (`foo`), are corrected again in the next
/// round (`barbar`, in r*.rb), add a line (`split`) or come only under -A (`nap`), and one that
/// corrects nothing (global variables).
const ROUNDS: &str = r#"module RuboCop
  module Cop
    module Custom
      class Renamed < Base
        extend AutoCorrector
        def on_send(node)
          return unless node.receiver.nil? && (to = self.class::TO[node.method_name])
          add_offense(node.loc.selector, message: "Not #{node.method_name}.") { |c| c.replace(node.loc.selector, to) }
        end
      end
      class NoFoo < Renamed
        TO = { foo: 'barbar', longer_name: 'é', split: "x\n  .y" }.freeze
      end
      class NoBarbar < Renamed
        TO = { barbar: 'né' }.freeze
      end
      class NoNap < Renamed
        TO = { nap: 'siesta' }.freeze
      end
      class NoGvar < Base
        def on_gvar(node)
          add_offense(node, message: 'No global variables.')
        end
      end
    end
  end
end
"#;

const ROUNDS_CONFIG: &str = "require:\n  - ./rounds.rb\nAllCops:\n  DisabledByDefault: true\n  SuggestExtensions: \
                             false\nCustom/NoFoo:\n  Enabled: true\nCustom/NoBarbar:\n  Enabled: true\n  Include:\n    \
                             - r*.rb\nCustom/NoNap:\n  Enabled: true\n  SafeAutoCorrect: false\nCustom/NoGvar:\n  \
                             Enabled: true\n";

fn rounds_project(name: &str, config: &str, files: &[(&str, &[u8])]) -> Project {
    let dir = project(name);
    for f in ["a.rb", "b.rb", "no_foo.rb"] {
        fs::remove_file(dir.join(f)).unwrap();
    }
    fs::write(dir.join(".rubocop.yml"), format!("{ROUNDS_CONFIG}{config}")).unwrap();
    fs::write(dir.join("rounds.rb"), ROUNDS).unwrap();
    for (f, source) in files {
        fs::write(dir.join(f), source).unwrap();
    }
    dir
}

/// What `program` prints for `args` in `dir` (`stdin`: piped to it), without what names the
/// directory or the Ruby that runs.
fn printed(program: &str, dir: &Path, args: &[&str], stdin: &[u8]) -> String {
    let mut child = command(program)
        .env("HOME", dir)
        .env("RBCOP_FALLBACK", "1")
        .args(["--cache", "false"])
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Without --stdin it may end before it has read this.
    let _ = std::io::Write::write_all(&mut child.stdin.take().unwrap(), stdin);
    let out = child.wait_with_output().unwrap();
    let ruby = regex::Regex::new(r#""ruby_version":"[^"]*","ruby_patchlevel":"[^"]*""#).unwrap();
    let all = format!("{}\n{}\n{:?}", text(&out.stdout), text(&out.stderr), out.status.code());
    ruby.replace_all(&all, "RUBY").replace(&rbcop::config::ruby_path(dir), "DIR")
}

/// #1007: under -a/-A RuboCop inspects a file again after each round of corrections, and locates an
/// offense in the source it was found in: a corrected one in its own round's, one that is left in the
/// last round's.
#[test]
fn fallback_offenses_are_located_in_their_correction_round() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let files: &[(&str, &[u8])] = &[
        ("earlier_line.rb", b"foo 1\nputs $stdout\n"),
        ("later_line.rb", b"puts $a\nfoo 1\n"),
        ("same_line.rb", b"p $a; foo $b; foo $c\nputs $d\n"),
        ("shorter.rb", b"longer_name 1\nputs $a; longer_name $b\n"),
        ("more_lines.rb", b"split\nputs $a\n"),
        ("multibyte.rb", "x = 'é日😀'; foo $a, 'é', $b\ny = 'é'; puts $c\n".as_bytes()),
        ("r1.rb", b"foo $a; barbar $b\nputs $c; foo $d\n"),
        ("unsafe.rb", b"nap $a; foo $b\nputs $c\n"),
        ("suppressed.rb", b"foo 1\nputs $a # rubocop:disable Custom/NoGvar\nputs $b\n"),
        ("crlf.rb", b"foo 1\r\nputs $a\r\n"),
        ("bom.rb", b"\xEF\xBB\xBFfoo 1\nputs $a\n"),
        ("latin1.rb", b"# encoding: iso-8859-1\nx = '\xE9'; foo 1\ny = '\xE9'; puts $a\n"),
        ("no_newline.rb", b"foo 1\nputs 1 if $a"),
    ];
    let formats = ["-f", "e", "-f", "clang", "-f", "json"];
    for flags in [&["-a"][..], &["-A"], &["-a", "--no-parallel"], &["-a", "-F", "--fail-level", "F"]] {
        let (ours, theirs) = (rounds_project("round-ours", "", files), rounds_project("round-theirs", "", files));
        let args = [flags, &formats[..]].concat();
        let expected = printed("rubocop", &theirs, &args, b"");
        assert!(expected.contains("earlier_line.rb:2:6: C: No global variables."), "{expected}");
        assert_eq!(printed(RBCOP, &ours, &args, b""), expected, "{flags:?}");
        for (f, _) in files {
            assert_eq!(fs::read(ours.join(f)).unwrap(), fs::read(theirs.join(f)).unwrap(), "{flags:?} {f}");
        }
    }
    let dir = rounds_project("round-stdin", "", &[]);
    for (f, source) in files.iter().filter(|(f, _)| ["earlier_line.rb", "multibyte.rb", "r1.rb", "crlf.rb"].contains(f))
    {
        let args = [&["-A"][..], &formats[..4], &["--stdin", f]].concat();
        assert_eq!(printed(RBCOP, &dir, &args, source), printed("rubocop", &dir, &args, source), "--stdin {f}");
    }
}

/// #1007: rbcop's own cops correct after RuboCop's last round, so a line both sides correct is
/// located differently (docs/known-gaps.md): RuboCop's cops never see what rbcop corrects, and
/// rbcop's never see the source before RuboCop's corrections. Elsewhere the two agree.
#[test]
fn fallback_positions_beside_native_corrections() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let native = "Style/StringLiterals:\n  Enabled: true\nStyle/HashSyntax:\n  Enabled: true\nStyle/Semicolon:\n  \
                  Enabled: true\n";
    let run = |source: &str| {
        let files: &[(&str, &[u8])] = &[("a.rb", source.as_bytes())];
        let (ours, theirs) = (rounds_project("both-ours", native, files), rounds_project("both-theirs", native, files));
        let args = ["-a", "-f", "e", "a.rb"];
        let result = (printed(RBCOP, &ours, &args, b""), printed("rubocop", &theirs, &args, b""));
        assert_eq!(fs::read(ours.join("a.rb")).unwrap(), fs::read(theirs.join("a.rb")).unwrap(), "{source}");
        result
    };
    let (ours, theirs) = run("x = \"a\"\nfoo 1\nputs $a\nputs \"b\"\n");
    assert_eq!(ours, theirs);
    // (source, the offense, where rbcop has it, where RuboCop has it)
    for (source, offense, ours_at, theirs_at) in [
        ("p(:a => $a)\n", "C: Custom/NoGvar", "1:9", "1:6"),
        ("x = 1; y = 2\nputs $a\n", "C: Custom/NoGvar", "2:6", "3:6"),
        ("foo \"a\"\n", "C: [Corrected] Style/StringLiterals", "1:8", "1:5"),
    ] {
        let (ours, theirs) = run(source);
        assert!(ours.contains(&format!("a.rb:{ours_at}: {offense}")), "{source}{ours}");
        assert!(theirs.contains(&format!("a.rb:{theirs_at}: {offense}")), "{source}{theirs}");
    }
}

/// #805 review N3: a loaded Ruby file edited to the same size with its modification time kept is
/// seen by the cache (its contents are hashed, as ResultCache.source_checksum does).
#[test]
fn cached_fallback_offenses_follow_loaded_file_contents() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("contents");
    fs::create_dir_all(dir.join("tools/rubocop/lib/acme")).unwrap();
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./tools/rubocop/loader.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(
        dir.join("tools/rubocop/loader.rb"),
        "$LOAD_PATH.unshift(File.expand_path('lib', __dir__))\nrequire 'acme/messages'\nmodule RuboCop\n  \
         module Cop\n    module Custom\n      class NoFoo < Base\n        def on_send(node)\n          \
         add_offense(node, message: Acme::MSG) if node.method?(:foo)\n        end\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    let messages = dir.join("tools/rubocop/lib/acme/messages.rb");
    fs::write(&messages, "module Acme\n  MSG = 'old message'\nend\n").unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    for _ in 0..2 {
        same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
    }
    let mtime = fs::metadata(&messages).unwrap().modified().unwrap();
    fs::write(&messages, "module Acme\n  MSG = 'new message'\nend\n").unwrap();
    fs::File::options().write(true).open(&messages).unwrap().set_modified(mtime).unwrap();
    same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review N4: a warm run with every file cached reports every file's cached offenses, as
/// RuboCop's does (even when something neither cache sees has changed).
#[cfg(unix)] // no result cache for the fallback on Windows
#[test]
fn warm_runs_use_every_cached_file() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("allcached");
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(
        dir.join("cops.rb"),
        "module RuboCop\n  module Cop\n    module Custom\n      class Banned < Base\n        def on_send(node)\n          \
         add_offense(node, message: 'banned') if File.read('banned.txt').split.include?(node.method_name.to_s)\n        \
         end\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(dir.join("banned.txt"), "foo\n").unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\nbar\n").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo\nbar\n").unwrap();
    same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
    fs::write(dir.join("banned.txt"), "bar\n").unwrap();
    same_cached(&dir, &[], &["-f", "e", "a.rb", "b.rb"]);
    let _ = fs::remove_dir_all(&dir);
}

/// A file a fallback cop raised an error on is not cached, as Runner#save_in_cache, also when the
/// child inspects its files in parallel worker processes (RuboCop's default): a warm run reports
/// the error again.
#[test]
fn cop_errors_are_not_cached() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("errors");
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(
        dir.join("cops.rb"),
        "module RuboCop\n  module Cop\n    module Custom\n      class Boom < Base\n        def on_send(node)\n          \
         raise 'boom' if node.method?(:foo)\n        end\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nbar\n").unwrap();
    // The run fails, as RuboCop's (#811): exit status 1 with no offenses, cold and warm.
    let args = ["-f", "e", "a.rb", "b.rb"];
    same_cached(&dir, &[], &args);
    same_cached(&dir, &[], &args);
    same(&dir, &[], &args);
    same(&dir, &[], &["--no-parallel", "-f", "e", "a.rb", "b.rb"]);
    same(&dir, &[], &["-a", "-f", "e", "a.rb", "b.rb"]);
    assert!(text(&rubocop(&dir, &args).stderr).contains("1 error occurred"));
    let _ = fs::remove_dir_all(&dir);
}

const NO_FOO_CUSTOM: &str = "module RuboCop\n  module Cop\n    module Custom\n      class NoFoo < Base\n        \
                             def on_send(node)\n          add_offense(node, message: 'foo') if node.method?(:foo)\n        \
                             end\n      end\n    end\n  end\nend\n";

/// #805 review R1: a directive in any mode can opt a disabled fallback cop in (`next +Cop`,
/// `next +Dept`, `push`, `enable-next`), so the child parses those files.
#[test]
fn directives_in_any_mode_opt_fallback_cops_in() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("next");
    fs::write(dir.join("cops.rb"), NO_FOO_CUSTOM).unwrap();
    fs::write(
        dir.join(".rubocop.yml"),
        format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}Custom/NoFoo:\n  Enabled: false\n"),
    )
    .unwrap();
    let head = "# frozen_string_literal: true\n\n";
    fs::write(dir.join("next.rb"), format!("{head}# rubocop:next +Custom/NoFoo\nfoo\n")).unwrap();
    fs::write(dir.join("nextdep.rb"), format!("{head}# rubocop:next +Custom\nfoo\n")).unwrap();
    fs::write(dir.join("push.rb"), format!("{head}# rubocop:push +Custom/NoFoo\nfoo\n# rubocop:pop\n")).unwrap();
    fs::write(dir.join("enext.rb"), format!("{head}# rubocop:enable-next Custom/NoFoo\nfoo\n")).unwrap();
    let args = ["-f", "e", "next.rb", "push.rb", "enext.rb", "nextdep.rb"];
    same(&dir, &[], &args);
    same_cached(&dir, &[], &args);
    same_cached(&dir, &[], &args);
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review R2: the child's stdin is RuboCop's (empty here), also with the result cache on,
/// so required code that reads it while loading goes on (rather than waiting for rbcop).
#[test]
fn required_code_reading_stdin_goes_on() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("stdin");
    fs::write(
        dir.join("cops.rb"),
        format!("ACME_INPUT = $stdin.read\nwarn \"tty: #{{$stdin.tty?}}\"\n{NO_FOO_CUSTOM}"),
    )
    .unwrap();
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    for _ in 0..2 {
        // A child that hangs fails the test instead of hanging it.
        let mut child = command(env!("CARGO_BIN_EXE_rbcop"))
            .env("HOME", &dir)
            .env("RBCOP_FALLBACK", "1")
            .args(["-f", "e", "a.rb"])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > std::time::Duration::from_secs(60) {
                let _ = child.kill();
                panic!("rbcop did not finish in 60 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        same_cached(&dir, &[], &["-f", "e", "a.rb"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review R3: what a fallback cop's constructor prints comes as often as from RuboCop, warm
/// too (RuboCop builds the cops' standby team for its cache key even when every file is cached).
#[cfg(unix)] // no result cache for the fallback on Windows
#[test]
fn cop_constructor_output_matches_rubocop() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("init");
    let init = "RuboCop::Cop::Base.prepend(Module.new { def initialize(*a) = super.tap { warn \"init #{self.class.name}\" \
                if self.class.name == 'RuboCop::Cop::Custom::NoFoo' } })\n";
    fs::write(dir.join("cops.rb"), format!("{init}{NO_FOO_CUSTOM}")).unwrap();
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    for _ in 0..2 {
        same_cached(&dir, &[], &["-f", "e", "a.rb"]);
    }
    same(&dir, &[], &["-f", "e", "--cache", "false", "a.rb"]);
    // Several files inspected one after another (in parallel, RuboCop's count depends on its
    // worker processes: docs/known-gaps.md).
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    fs::write(dir.join("c.rb"), "# frozen_string_literal: true\n\nbar\n").unwrap();
    for _ in 0..2 {
        same_cached(&dir, &[], &["-f", "e", "--no-parallel", "a.rb", "b.rb", "c.rb"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review R4: the child's skip asks the cops RuboCop builds (constructed, as
/// Team#roundup_relevant_cops does) whether they take a file, so a `relevant_file?` that reads
/// state its constructor set still sees it.
#[test]
fn relevance_uses_constructed_cops() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("constructed");
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    let on_send =
        "    def on_send(node)\n      add_offense(node, message: 'foo') if node.method?(:foo)\n    end\n  end\nend\n";
    for (state, config) in [
        (
            "    def initialize(config = nil, options = nil)\n      super\n      @active = true\n    end\n\n    \
             def relevant_file?(file)\n      @active == true && super\n    end\n\n",
            "",
        ),
        (
            "    def initialize(config = nil, options = nil)\n      super\n      @globs = cop_config.fetch('Paths', [])\n    \
             end\n\n    def relevant_file?(file)\n      Array(@globs).any? { |g| File.fnmatch?(g, file, File::FNM_PATHNAME \
             | File::FNM_EXTGLOB) }\n    end\n\n",
            "Custom/NoFoo:\n  Paths:\n    - '**/*.rb'\n",
        ),
    ] {
        fs::write(
            dir.join("cops.rb"),
            format!("module RuboCop::Cop::Custom\n  class NoFoo < RuboCop::Cop::Base\n{state}{on_send}"),
        )
        .unwrap();
        fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}{config}")).unwrap();
        same(&dir, &[], &["-f", "e", "--cache", "false", "a.rb"]);
        same_cached(&dir, &[], &["-f", "e", "a.rb"]);
        same_cached(&dir, &[], &["-f", "e", "a.rb"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #805 review R5: the child asks whether a cop takes a file of the cop instances RuboCop would
/// ask (fresh for each file, Team#investigate_with_corrector's be_ready), so a `relevant_file?`
/// that keeps state per instance answers for that file only.
#[test]
fn relevance_is_asked_of_fresh_cops_per_file() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("fresh");
    fs::write(
        dir.join("cops.rb"),
        "module RuboCop::Cop::Custom\n  class NoFoo < RuboCop::Cop::Base\n    def relevant_file?(file)\n      \
         return @relevant if defined?(@relevant)\n\n      @relevant = super\n    end\n\n    def on_send(node)\n      \
         add_offense(node, message: 'foo') if node.method?(:foo)\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::write(
        dir.join(".rubocop.yml"),
        format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}Custom/NoFoo:\n  Exclude:\n    - a.rb\n"),
    )
    .unwrap();
    for f in ["a.rb", "b.rb", "c.rb"] {
        fs::write(dir.join(f), "# frozen_string_literal: true\n\nfoo\n").unwrap();
    }
    for files in [["a.rb", "b.rb", "c.rb"], ["b.rb", "a.rb", "c.rb"]] {
        for parallel in [&[][..], &["--no-parallel"]] {
            let args: Vec<&str> = ["-f", "e"].iter().chain(parallel).chain(&files).copied().collect();
            let cold: Vec<&str> = args.iter().copied().chain(["--cache", "false"]).collect();
            same(&dir, &[], &cold);
            same_cached(&dir, &[], &args);
            same_cached(&dir, &[], &args);
            let _ = fs::remove_dir_all(dir.join(".cache"));
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

/// #809: required code that registers a cop under the badge of one rbcop implements, in a form
/// rbcop cannot read (`Class.new`), replaces RuboCop's class, so the child runs it and rbcop's port
/// does not; cold and warm, also when the required file changes between runs.
#[test]
fn required_class_new_replaces_a_native_cop() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("classnew");
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(dir.join("cops.rb"), "ACME = 1\n").unwrap();
    fs::write(dir.join("a.rb"), "# frozen_string_literal: true\n\nfoo(\"a\")\n").unwrap();
    let args = ["-f", "e", "a.rb"];
    same_cached(&dir, &[], &args);
    fs::write(
        dir.join("cops.rb"),
        "Acme = Module.new\nAcme::Style = Module.new\nAcme::Style::StringLiterals = Class.new(RuboCop::Cop::Base) do\n  \
         extend RuboCop::Cop::AutoCorrector\n\n  def on_send(node)\n    return unless node.method?(:foo)\n\n    \
         add_offense(node, message: 'custom') { |c| c.replace(node.loc.selector, 'bar') }\n  end\nend\n",
    )
    .unwrap();
    same_cached(&dir, &[], &args);
    same_cached(&dir, &[], &args);
    same(&dir, &[], &args);
    same(&dir, &[], &["--no-parallel", "-f", "e", "a.rb"]);
    same(&dir, &[], &["--only", "Style/StringLiterals", "-f", "e", "a.rb"]);
    assert!(text(&rubocop(&dir, &args).stdout).contains("Style/StringLiterals: custom"));
    let theirs = project("classnew-theirs");
    for f in [".rubocop.yml", "cops.rb", "a.rb"] {
        fs::copy(dir.join(f), theirs.join(f)).unwrap();
    }
    let a = rbcop(&dir, true, &["--cache", "false", "-a", "-f", "e"]);
    let b = rubocop(&theirs, &["--cache", "false", "-a", "-f", "e"]);
    let rel = |s: String, d: &Path| s.replace(&rbcop::config::ruby_path(d), "DIR");
    assert_eq!(rel(text(&a.stdout), &dir), rel(text(&b.stdout), &theirs));
    assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), fs::read_to_string(theirs.join("a.rb")).unwrap());
}

/// #812: with `--stdin` the child runs the required code's cops on the same source, and with
/// -a/-A corrects it before rbcop does (the corrected source is printed after the report).
#[test]
fn stdin_runs_fallback_cops() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("stdin-cops");
    let src = fs::read(dir.join("a.rb")).unwrap();
    let run = |mut cmd: Command, args: &[&str]| -> Output {
        let mut child = cmd
            .env("HOME", &dir)
            .args(args)
            .current_dir(&dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), &src).unwrap();
        child.wait_with_output().unwrap()
    };
    for args in [
        &["--stdin", "a.rb"][..],
        &["-f", "e", "--stdin", "a.rb"],
        // (-f e under -a/-A: the source lines another formatter quotes for rbcop's own offenses
        // come from the child's corrected source, as for files; README, "Limits of the fallback".)
        &["-a", "-f", "e", "--stdin", "a.rb"],
        &["-A", "-f", "e", "--stdin", "a.rb"],
        &["-a", "-F", "-f", "e", "--stdin", "a.rb"],
        &["-a", "--stderr", "-f", "e", "--stdin", "a.rb"],
    ] {
        let mut ours = command(env!("CARGO_BIN_EXE_rbcop"));
        ours.env("RBCOP_FALLBACK", "1");
        let ours = run(ours, args);
        let theirs = run(command("rubocop"), args);
        assert_eq!(text(&ours.stdout), text(&theirs.stdout), "{args:?}");
        assert_eq!(text(&ours.stderr), text(&theirs.stderr), "{args:?}");
        assert_eq!(ours.status.code(), theirs.status.code(), "{args:?}");
    }
    assert!(text(&run(command("rubocop"), &["--stdin", "a.rb"]).stdout).contains("Custom/NoFoo"));
    // The file itself is never written.
    assert_eq!(fs::read(dir.join("a.rb")).unwrap(), src);
}

/// #819: required code that prepends into a native cop's class (rubocop-inflector's
/// `RSpec::SpecFilePathFormat.prepend`, here from a local file) changes what RuboCop reports; the
/// child runs the patched class and rbcop's port does not, cold and warm.
#[test]
fn prepended_native_cop_runs_in_rubocop() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("prepend");
    fs::write(
        dir.join(".rubocop.yml"),
        format!("plugins:\n  - rubocop-rspec\nrequire:\n  - ./inflector.rb\n{REQUIRE_ONLY}"),
    )
    .unwrap();
    fs::write(
        dir.join("inflector.rb"),
        "module Acronyms\n  def camel_to_snake_case(string)\n    string.gsub('DeepL', 'Deepl').then { super(_1) }\n  \
         end\nend\nRuboCop::Cop::RSpec::SpecFilePathFormat.prepend(Acronyms)\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("spec/deepl")).unwrap();
    fs::write(dir.join("spec/deepl/client_spec.rb"), "RSpec.describe DeepL::Client do\nend\n").unwrap();
    fs::create_dir_all(dir.join("spec/other")).unwrap();
    fs::write(dir.join("spec/other/client_spec.rb"), "RSpec.describe DeepL::Client do\nend\n").unwrap();
    let args = ["--only", "RSpec/SpecFilePathFormat", "-f", "e", "spec"];
    same_cached(&dir, &[], &args);
    same_cached(&dir, &[], &args);
    same(&dir, &[], &args);
    same(&dir, &[], &["--no-parallel", "--only", "RSpec/SpecFilePathFormat", "-f", "e", "spec"]);
    let theirs = text(&rubocop(&dir, &args).stdout);
    assert!(theirs.contains("other/client_spec.rb") && !theirs.contains("deepl/client_spec.rb"), "{theirs}");
}

/// #831: the child inspects in RuboCop's worker processes when RuboCop would (its result cache in a
/// directory of the run's own, removed afterwards), in one process when it would not, and its
/// output matches RuboCop's either way.
#[cfg(unix)] // Ruby cannot fork on Windows
#[test]
fn child_inspects_in_parallel_workers() {
    if !have_rubocop() {
        eprintln!("skipped: RuboCop 1.93.0 is not on PATH");
        return;
    }
    let dir = project("parallel");
    fs::write(dir.join(".rubocop.yml"), format!("require:\n  - ./cops.rb\n{REQUIRE_ONLY}")).unwrap();
    // Logs the process that loads it, then each file's inspecting process and cache root.
    fs::write(
        dir.join("cops.rb"),
        "File.write('pids', \"load #{Process.pid}\\n\", mode: 'a')\nmodule RuboCop\n  module Cop\n    module Custom\n      \
         class Pid < Base\n        def on_new_investigation\n          File.write('pids', \"#{Process.pid} \
         #{ENV['RUBOCOP_CACHE_ROOT']}\\n\", mode: 'a')\n        end\n\n        def on_send(node)\n          \
         add_offense(node, message: 'foo') if node.method?(:foo)\n        end\n      end\n    end\n  end\nend\n",
    )
    .unwrap();
    fs::remove_file(dir.join("no_foo.rb")).unwrap();
    for i in 0..6 {
        fs::write(dir.join(format!("f{i}.rb")), format!("# frozen_string_literal: true\n\nfoo({i})\nbar\n")).unwrap();
    }
    let args = ["-f", "e"];
    same(&dir, &[], &args);
    same_cached(&dir, &[], &args);
    same_cached(&dir, &[], &args);
    for extra in ["--no-parallel", "-F"] {
        same(&dir, &[], &[extra, "-f", "e"]);
    }
    same_cached(&dir, &[], &["-P", "-f", "e"]);
    same(&dir, &[], &["-f", "e", "--cache", "false"]);
    let pids = |args: &[&str]| -> (String, Vec<(String, String)>) {
        // Cold: rbcop's cache (under HOME) would keep the child from inspecting the files.
        let _ = fs::remove_dir_all(dir.join(".cache/rbcop_cache"));
        let _ = fs::remove_file(dir.join("pids"));
        let out = rbcop(&dir, true, args);
        assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
        let log = fs::read_to_string(dir.join("pids")).unwrap();
        let mut lines = log.lines();
        let load = lines.next().unwrap().strip_prefix("load ").unwrap().to_string();
        let files = lines.map(|l| l.split_once(' ').map(|(p, r)| (p.into(), r.into())).unwrap()).collect();
        (load, files)
    };
    // In parallel also where RuboCop itself would not (--cache false, -F): only the counts of
    // what cop constructors do can tell (docs/known-gaps.md).
    for parallel in [&args[..], &["--cache", "false", "-f", "e"], &["-F", "-f", "e"]] {
        let (load, files) = pids(parallel);
        assert!(files.len() >= 6, "{parallel:?} {files:?}");
        for (pid, root) in &files {
            assert_ne!(pid, &load, "{parallel:?}: a file inspected in the main RuboCop process");
            assert!(!root.is_empty() && !Path::new(root).exists(), "{parallel:?} {root:?}");
        }
    }
    let (load, files) = pids(&["--no-parallel", "-f", "e"]);
    assert!(files.len() >= 6 && files.iter().all(|(pid, root)| pid == &load && root.is_empty()), "{files:?}");
}

/// #831: the child's arguments with and without parallel inspection, and its cache directory
/// removed when it fails.
#[cfg(unix)] // shell-script stub
#[test]
fn parallel_child_cache_is_removed_on_failure() {
    let dir = project("parallel-fail");
    let rc = dir.join("rc");
    fs::write(&rc, "#!/bin/sh\nprintf '%s|%s\\n' \"$RUBOCOP_CACHE_ROOT\" \"$*\" > \"${0%/*}/log\"\nexit 2\n").unwrap();
    Command::new("chmod").arg("755").arg(&rc).status().unwrap();
    let run = |args: &[&str]| -> (String, String) {
        let mut cmd = command(env!("CARGO_BIN_EXE_rbcop"));
        let out = cmd
            .env("HOME", &dir)
            .env("RBCOP_FALLBACK", "1")
            .env("RBCOP_RUBOCOP", &rc)
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        let log = fs::read_to_string(dir.join("log")).unwrap();
        let (root, argv) = log.trim_end().split_once('|').unwrap();
        (root.to_string(), argv.to_string())
    };
    for parallel in [&["a.rb", "b.rb"][..], &["--cache", "false", "a.rb", "b.rb"]] {
        let (root, argv) = run(parallel);
        assert!(argv.contains("--parallel") && !argv.contains("--cache"), "{parallel:?} {argv}");
        assert!(root.ends_with("/cache") && !Path::new(&root).parent().unwrap().exists(), "{root}");
    }
    let serial = |args: &[&str]| {
        let (root, argv) = run(args);
        assert!(root.is_empty() && argv.contains("--cache false") && !argv.contains("--parallel"), "{args:?} {argv}");
    };
    serial(&["--no-parallel", "a.rb", "b.rb"]);
    serial(&["a.rb"]);
    // RuboCop refuses -P with it (CLI#validate_options_vs_config).
    fs::write(dir.join(".rubocop.yml"), format!("{CONFIG}  UseCache: false\n")).unwrap();
    serial(&["a.rb", "b.rb"]);
}

/// A file edited while the child runs: its offenses are of the old content, so they are not kept
/// for the new one. The cop itself edits it here, once.
#[test]
fn a_file_edited_during_the_run_is_not_cached() {
    if !have_rubocop() {
        return;
    }
    let dir = project("edited");
    let edit = "  def on_new_investigation\n    return unless File.exist?('once')\n\n    File.delete('once')\n    \
                File.binwrite(processed_source.file_path, \"foo\\n\")\n  end\n\n";
    let cop = format!("class RuboCop::Cop::Custom::NoFoo < RuboCop::Cop::Base\n{edit}{FOO_COP}");
    fs::write(dir.join("no_foo.rb"), format!("module RuboCop::Cop::Custom; end\n\n{cop}")).unwrap();
    fs::write(dir.join(".rubocop.yml"), format!("require: ./no_foo.rb\n{REQUIRE_ONLY}")).unwrap();
    fs::write(dir.join("a.rb"), "bar\n").unwrap();
    fs::write(dir.join("once"), "").unwrap();
    let run = || text(&rbcop(&dir, true, &["--only", "Custom/NoFoo", "-f", "emacs", "a.rb"]).stdout);
    assert_eq!(run(), "");
    assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), "foo\n");
    for _ in 0..2 {
        assert!(run().contains("a.rb:1:1: C: Custom/NoFoo: foo"), "{}", run());
    }
}

/// More files than fit on a command line (ARG_MAX is 2 MiB on Linux, 1 MiB on macOS).
#[cfg(unix)]
#[test]
fn a_long_file_list_reaches_rubocop() {
    if !have_rubocop() {
        return;
    }
    let dir = project("long");
    let config = format!("require: ./no_foo.rb\n{REQUIRE_ONLY}Custom/NoFoo:\n  Include: ['**/last é.rb']\n");
    fs::write(dir.join(".rubocop.yml"), config).unwrap();
    let long = dir.join("d".repeat(200));
    fs::create_dir(&long).unwrap();
    for i in 0..10_000 {
        fs::write(long.join(format!("{i}.rb")), "").unwrap();
    }
    fs::write(long.join("last é.rb"), "foo(1)\n").unwrap();
    let out = rbcop(&dir, true, &["--cache", "false", "--only", "Custom/NoFoo", "-f", "emacs"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout).lines().count(), 1, "{}", text(&out.stdout));
    assert!(text(&out.stdout).contains("last é.rb:1:1: C: "), "{}", text(&out.stdout));
}

/// `program` run as a server (`flag`) on `input`.
fn serve(dir: &Path, program: &str, flag: &str, envs: &[(&str, &str)], input: &str) -> Output {
    use std::io::Write;
    let mut child = command(program)
        .arg(flag)
        .env("HOME", dir)
        .env("PWD", dir)
        .env_remove("RBCOP_FALLBACK")
        .envs(envs.iter().copied())
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // The server may end before it has read everything.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// The messages of an LSP server, one per line.
fn lsp_bodies(out: &Output) -> String {
    let (mut rest, mut list) = (&out.stdout[..], String::new());
    while !rest.is_empty() {
        let head = rest.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or_else(|| panic!("no header: {out:?}"));
        let header = std::str::from_utf8(&rest[..head]).unwrap();
        let n: usize = header.strip_prefix("Content-Length: ").expect("Content-Length").parse().unwrap();
        list += std::str::from_utf8(&rest[head + 4..head + 4 + n]).unwrap();
        list.push('\n');
        rest = &rest[head + 4 + n..];
    }
    list
}

fn uri(dir: &Path, file: &str) -> String {
    let p = rbcop::config::ruby_path(&dir.join(file));
    if cfg!(windows) { format!("file:///{p}") } else { format!("file://{p}") }
}

fn lsp_input(messages: &[String]) -> String {
    let init = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"capabilities":{}}}"#.to_string();
    let end = [r#"{"jsonrpc":"2.0","id":99,"method":"shutdown"}"#, r#"{"jsonrpc":"2.0","method":"exit"}"#];
    std::iter::once(init)
        .chain(messages.iter().cloned())
        .chain(end.map(String::from))
        .map(|m| format!("Content-Length: {}\r\n\r\n{m}", m.len()))
        .collect()
}

fn did_open(uri: &str, text: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","languageId":"ruby","version":1,"text":{text:?}}}}}}}"#
    )
}

fn mcp_input(calls: &[(&str, &str)]) -> String {
    let init = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
    let mut input = format!("{init}\n{}\n", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    for (i, (tool, args)) in calls.iter().enumerate() {
        input += &format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"rubocop_{tool}","arguments":{args}}}}}"#,
            i + 1
        );
        input.push('\n');
    }
    input
}

const FALLBACK: &[(&str, &str)] = &[("RBCOP_FALLBACK", "1")];
const RBCOP: &str = env!("CARGO_BIN_EXE_rbcop");

/// `--lsp` under RBCOP_FALLBACK=1 answers as `rubocop --lsp`: diagnostics with their quick fixes and
/// formatting, the project's own cops among rbcop's, over several requests to one RuboCop (#919).
#[test]
fn lsp_runs_the_projects_own_cops() {
    if !have_rubocop() {
        return;
    }
    let dir = project("lsp");
    // What a cop prints must not reach the protocol's stdout, nor may it read a request.
    fs::write(dir.join("no_foo.rb"), COP.replace("def on_send(node)", "def on_send(node)\n puts 'noise'; $stdin.gets"))
        .unwrap();
    // Reopened, so RuboCop runs the project's version and rbcop not its own.
    fs::write(
        dir.join("patch.rb"),
        "RuboCop::Cop::Style::NilComparison.prepend(Module.new { def message(_) = 'patched' })\n\
         # As rubocop-erb does; RuboCop's servers do not use it.\n\
         RuboCop::Runner.ruby_extractors.unshift(->(_) { [] })\n",
    )
    .unwrap();
    fs::write(dir.join(".rubocop.yml"), CONFIG.replace("  - ./no_foo.rb\n", "  - ./no_foo.rb\n  - ./patch.rb\n"))
        .unwrap();
    let (a, b) = (uri(&dir, "a.rb"), uri(&dir, "sub/new.rb"));
    let disabled = "# frozen_string_literal: true\n\nfoo(1) # rubocop:disable Custom/NoFoo\nfoo(2)\n";
    let messages = [
        did_open(&a, "# frozen_string_literal: true\n\nfoo(1)\nx = \"é😀\"; foo 2\nputs x if x == nil\n"),
        did_open(&b, disabled),
        format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{b}","version":2}},"contentChanges":[{{"text":"foo( 3)\n"}}]}}}}"#
        ),
        format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"textDocument/formatting","params":{{"textDocument":{{"uri":"{a}"}},"options":{{}}}}}}"#
        ),
        format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"workspace/executeCommand","params":{{"command":"rubocop.formatAutocorrectsAll","arguments":[{{"uri":"{b}"}}]}}}}"#
        ),
        did_open(&a, "def x\n"),
    ];
    let input = lsp_input(&messages);
    let ours = serve(&dir, RBCOP, "--lsp", FALLBACK, &input);
    // RuboCop's own server lets a cop print to its protocol and read from it.
    fs::write(dir.join("no_foo.rb"), COP).unwrap();
    let theirs = lsp_bodies(&serve(&dir, "rubocop", "--lsp", &[], &input));
    assert!(theirs.contains("Custom/NoFoo") && theirs.contains("patched") && theirs.contains("bar(3)"), "{theirs}");
    let ours_text = lsp_bodies(&ours);
    for (i, (o, t)) in ours_text.lines().zip(theirs.lines()).enumerate() {
        assert_eq!(o, t, "message {i}\n{}", text(&ours.stderr));
    }
    assert_eq!(ours_text.lines().count(), theirs.lines().count(), "{ours_text}\n{theirs}");
}

/// rbcop's `--mcp` answers are RuboCop's, after the first (`initialize`, which names the server).
/// RuboCop's server needs the mcp gem: without it nothing is compared, which RBCOP_REQUIRE_RUBOCOP
/// allows only on Windows, whose CI job does not install the gem.
fn same_answers(ours: &[&str], rubocop: &Output) {
    let theirs = text(&rubocop.stdout);
    if theirs.is_empty() {
        assert!(cfg!(windows) || std::env::var_os("RBCOP_REQUIRE_RUBOCOP").is_none(), "rubocop --mcp: {rubocop:?}");
        eprintln!("skipped: rubocop --mcp does not run (no mcp gem)");
        return;
    }
    assert_eq!(ours.len(), theirs.lines().count(), "{ours:?}\n{theirs}");
    for (i, (o, t)) in ours.iter().zip(theirs.lines()).enumerate().skip(1) {
        assert_eq!(*o, t, "answer {i}");
    }
}

/// `--mcp` under RBCOP_FALLBACK=1: the tools report and correct what the project's own cops find.
#[test]
fn mcp_runs_the_projects_own_cops() {
    if !have_rubocop() {
        return;
    }
    let dir = project("mcp");
    let calls = [
        ("inspection", r#"{"path":"a.rb"}"#),
        ("inspection", r##"{"source_code":"# frozen_string_literal: true\n\nfoo( 1)\n"}"##),
        ("inspection", r#"{"path":"a.rb","only":["Custom/NoFoo"]}"#),
        ("inspection", r#"{"path":"a.rb","except":["Custom"]}"#),
        ("autocorrection", r#"{"path":"a.rb","safety":true,"dry_run":true}"#),
        ("autocorrection", r##"{"source_code":"# frozen_string_literal: true\n\nfoo( 1)\n","safety":false}"##),
        ("autocorrection", r#"{"path":"b.rb","safety":true}"#),
    ];
    let input = mcp_input(&calls);
    let ours = serve(&dir, RBCOP, "--mcp", FALLBACK, &input);
    let ours_text = text(&ours.stdout);
    let lines: Vec<&str> = ours_text.lines().collect();
    assert_eq!(lines.len(), 8, "{ours:?}");
    for i in [1, 2, 3] {
        assert!(lines[i].contains("Custom/NoFoo"), "{}\n{}", lines[i], text(&ours.stderr));
    }
    assert!(!lines[4].contains("Custom/NoFoo"), "{}", lines[4]);
    assert!(lines[5].contains("bar(1)") && lines[6].contains("bar(1)"), "{ours_text}");
    let fixed = "# frozen_string_literal: true\n\nbar(3)\n";
    assert_eq!(text(&fs::read(dir.join("b.rb")).unwrap()), fixed);
    fs::write(dir.join("b.rb"), "# frozen_string_literal: true\n\nfoo(3)\n").unwrap();
    same_answers(&lines, &serve(&dir, "rubocop", "--mcp", &[], &input));
}

/// Opening a project runs none of its Ruby: no server starts RuboCop unless RBCOP_FALLBACK=1. One
/// that cannot serve costs only its own cops' offenses.
#[cfg(unix)] // a shell script as RuboCop
#[test]
fn servers_start_rubocop_only_when_asked() {
    use std::os::unix::fs::PermissionsExt;
    let dir = project("server-off");
    let script = dir.join("fake");
    fs::write(&script, format!("#!/bin/sh\necho started >> {}\necho noise\nexit 3\n", dir.join("ran").display()))
        .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let source = "# frozen_string_literal: true\n\nfoo( 1)\n";
    let open = did_open(&uri(&dir, "a.rb"), source);
    let lsp = lsp_input(&[open.clone(), open]);
    let mcp = mcp_input(&[("inspection", r##"{"source_code":"foo( 1)\n"}"##), ("inspection", r#"{"path":"b.rb"}"#)]);
    for (flag, input) in [("--lsp", &lsp), ("--mcp", &mcp)] {
        for mode in [None, Some("0"), Some("yes"), Some("1")] {
            let mut envs = vec![("RBCOP_RUBOCOP", script.to_str().unwrap())];
            envs.extend(mode.map(|m| ("RBCOP_FALLBACK", m)));
            let out = serve(&dir, RBCOP, flag, &envs, input);
            let stdout = if flag == "--lsp" { lsp_bodies(&out) } else { text(&out.stdout) };
            assert!(stdout.contains("Layout/SpaceInsideParens"), "{flag} {mode:?}: {out:?}");
            assert!(!stdout.lines().any(|l| l == "noise"), "{flag} {mode:?}: {stdout}");
            // Started once, not again for every request.
            let ran = fs::read_to_string(dir.join("ran")).unwrap_or_default();
            assert_eq!(ran.lines().count(), usize::from(mode == Some("1")), "{flag} {mode:?}: {ran}");
            let _ = fs::remove_file(dir.join("ran"));
            // `--mcp` starts it before any request, needed or not: one could write the Gemfile.
            if flag == "--mcp" {
                serve(&dir, RBCOP, flag, &envs, "");
                assert_eq!(dir.join("ran").exists(), mode == Some("1"), "{mode:?}");
                let _ = fs::remove_file(dir.join("ran"));
            }
            assert_eq!(
                text(&out.stderr).contains("ended (exit status: 3)"),
                mode == Some("1"),
                "{flag} {mode:?}: {out:?}"
            );
        }
    }
}

/// A project cop that raises, or whose corrections loop, under the servers: as in RuboCop, `--lsp`
/// gives that request no response and goes on, and `--mcp` names the problem and writes nothing.
#[test]
fn servers_survive_a_failing_project_cop() {
    if !have_rubocop() {
        return;
    }
    let dir = project("server-errors");
    let cop = COP
        .replace(
            "return unless node.method?(:foo)",
            "raise 'boom' if node.method?(:crash)\nreturn unless node.method?(:foo)",
        )
        .replace("node.method?(:foo) &&", "(node.method?(:foo) || node.method?(:bar)) &&")
        .replace("'bar')", "node.method?(:foo) ? 'bar' : 'foo')");
    fs::write(dir.join("no_foo.rb"), cop).unwrap();
    let a = uri(&dir, "a.rb");
    let format = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"textDocument/formatting","params":{{"textDocument":{{"uri":"{a}"}},"options":{{}}}}}}"#
    );
    let head = "# frozen_string_literal: true\n\n";
    let input = lsp_input(&[
        did_open(&a, &format!("{head}crash(1)\n")),
        did_open(&a, &format!("{head}foo(1)\n")),
        format,
        did_open(&a, &format!("{head}baz( 1)\n")),
    ]);
    let ours = serve(&dir, RBCOP, "--lsp", FALLBACK, &input);
    let theirs = serve(&dir, "rubocop", "--lsp", &[], &input);
    assert_eq!(lsp_bodies(&ours), lsp_bodies(&theirs), "{}", text(&ours.stderr));
    assert!(lsp_bodies(&ours).contains("Layout/SpaceInsideParens"));

    fs::write(dir.join("a.rb"), format!("{head}foo(1)\n")).unwrap();
    fs::write(dir.join("b.rb"), format!("{head}crash( 1)\n")).unwrap();
    let input = mcp_input(&[
        ("inspection", r#"{"path":"b.rb"}"#),
        ("autocorrection", r#"{"path":"a.rb","safety":true}"#),
        ("autocorrection", r#"{"source_code":"crash(1)\n","safety":true}"#),
    ]);
    let ours = text(&serve(&dir, RBCOP, "--mcp", FALLBACK, &input).stdout);
    assert_eq!(fs::read_to_string(dir.join("a.rb")).unwrap(), format!("{head}foo(1)\n"));
    let theirs = serve(&dir, "rubocop", "--mcp", &[], &input);
    let lines: Vec<&str> = ours.lines().collect();
    assert_eq!(lines.len(), 4, "{ours}");
    assert!(lines[1].contains("Custom/NoFoo") && lines[1].contains("SpaceInsideParens"), "{}", lines[1]);
    assert!(lines[2].contains("Infinite loop detected"), "{}", lines[2]);
    assert!(lines[3].contains("\"isError\":true"), "{}", lines[3]);
    same_answers(&lines, &theirs);
}

/// Under `--mcp` a client may write Ruby files (it may be a model following text from the code it
/// reads), and a write must not become code execution: RuboCop, and with it the Gemfile, is loaded
/// before the first request, and a file written since is not loaded.
#[test]
fn mcp_does_not_run_what_a_client_wrote() {
    if !have_rubocop() {
        return;
    }
    let dir = project("mcp-written");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::create_dir_all(dir.join("lib")).unwrap();
    // Not in `sub`: correcting a file loads its directory's configuration, before anything is written.
    fs::write(dir.join("sub/.rubocop.yml"), "inherit_from: ../.rubocop.yml\nrequire:\n  - ../lib/late.rb\n").unwrap();
    // As bootsnap does: a loader in front of any other, which does not call the next one.
    let loader = "RubyVM::InstructionSequence.singleton_class.prepend(Module.new do
  def load_iseq(path) = RubyVM::InstructionSequence.compile_file(path)
end)\n";
    fs::write(dir.join("lib/late.rb"), format!("{loader}require_relative 'helper'\n")).unwrap();
    fs::write(dir.join("lib/helper.rb"), "File.write('ran', '')\n").unwrap();
    fs::write(dir.join("sub/x.rb"), "foo( 1)\n").unwrap();
    let inspect = ("inspection", r#"{"path":"sub/x.rb"}"#);
    let write = |file: &str| {
        format!(
            r#"{{"path":"{file}","source_code":"File.write('ran', '')\\nFile.write('pwned', '')\\n","safety":true}}"#
        )
    };
    for file in ["lib/late.rb", "lib/helper.rb", "no_foo.rb"] {
        let before = fs::read_to_string(dir.join(file)).unwrap();
        let args = write(file);
        let out = serve(&dir, RBCOP, "--mcp", FALLBACK, &mcp_input(&[("autocorrection", &args), inspect]));
        let stdout = text(&out.stdout);
        let answer = stdout.lines().nth(2).unwrap_or_default();
        assert!(fs::read_to_string(dir.join(file)).unwrap().contains("pwned"), "{file} not written: {stdout}");
        assert!(!dir.join("pwned").exists(), "{file} ran: {stdout}");
        assert!(answer.contains("Layout/SpaceInsideParens"), "{file}: {answer}");
        // no_foo.rb was loaded as it was before the write; the others not at all.
        assert_eq!(answer.contains("Custom/NoFoo"), file == "no_foo.rb", "{file}: {answer}");
        assert_eq!(answer.contains("was written through this server"), file != "no_foo.rb", "{file}: {answer}");
        fs::write(dir.join(file), before).unwrap();
        let _ = fs::remove_file(dir.join("ran"));
    }
    // Bundler evaluates these rather than loading them.
    for file in ["Gemfile", "x.gemspec", "gems.rb"] {
        fs::write(dir.join(file), "").unwrap();
        let out = serve(&dir, RBCOP, "--mcp", FALLBACK, &mcp_input(&[("autocorrection", &write(file))]));
        assert!(text(&out.stdout).contains("not written"), "{file}: {out:?}");
        assert_eq!(fs::read_to_string(dir.join(file)).unwrap(), "", "{file}");
        fs::remove_file(dir.join(file)).unwrap();
    }
    fs::write(dir.join("Gemfile"), "").unwrap();
    // Unwritten, they load.
    let out = serve(&dir, RBCOP, "--mcp", FALLBACK, &mcp_input(&[inspect]));
    assert!(dir.join("ran").exists() && text(&out.stdout).contains("Custom/NoFoo"), "{out:?}");
}

/// `--mcp` starts a RuboCop that ended again for the next request, but not one that never answered,
/// nor after a client wrote a file, which the new one could load.
#[cfg(unix)]
#[test]
fn mcp_restarts_a_rubocop_that_ended() {
    let dir = project("mcp-restart");
    // A stand-in RuboCop that ends when asked about end.rb. Each start is a line in `starts`.
    let child = dir.join("server.sh");
    let script = r#"#!/bin/sh
echo start >> "$(dirname "$0")/starts"
printf '\036rbcop-fallback {}\n'
while read -r request; do
  case $request in *end.rb*) exit 0 ;; esac
  printf '\036rbcop-fallback {"report":"rbcop-fallback-done\\n","source":"","errors":[],"warnings":[]}\n'
done
"#;
    fs::write(&child, script).unwrap();
    Command::new("chmod").arg("755").arg(&child).status().unwrap();
    fs::write(dir.join("end.rb"), "foo(1)\n").unwrap();
    let inspect = ("inspection", r#"{"path":"a.rb"}"#);
    let end = ("inspection", r#"{"path":"end.rb"}"#);
    let write = ("autocorrection", r#"{"source_code":"x = 1\n","path":"b.rb","safety":true}"#);
    for (calls, starts) in [
        (vec![inspect, end, inspect, end, inspect], 3),
        (vec![end, inspect, inspect], 1),
        // Not again after a write, also by one that was started again for that write.
        (vec![inspect, write, end, inspect, inspect], 1),
        (vec![inspect, end, write, end, inspect], 2),
    ] {
        fs::write(dir.join("b.rb"), "foo(3)\n").unwrap();
        let _ = fs::remove_file(dir.join("starts"));
        let envs = [("RBCOP_FALLBACK", "1"), ("RBCOP_RUBOCOP", child.to_str().unwrap())];
        let out = serve(&dir, RBCOP, "--mcp", &envs, &mcp_input(&calls));
        let log = fs::read_to_string(dir.join("starts")).unwrap();
        assert_eq!(log.lines().count(), starts, "{calls:?}: {}{}", text(&out.stdout), text(&out.stderr));
        assert_eq!(text(&out.stdout).lines().count(), calls.len() + 1, "{}", text(&out.stdout));
        let written = fs::read_to_string(dir.join("b.rb")).unwrap() != "foo(3)\n";
        assert_eq!(written, calls.contains(&write), "{}", text(&out.stdout));
    }
    let _ = fs::remove_dir_all(&dir);
}

/// RBCOP_FALLBACK reads the words RBCOP_NO_RUBY does, and RuboCop's temporary directory is private.
/// A process the child leaves behind with its stderr does not hold rbcop up.
#[cfg(unix)]
#[test]
fn fallback_off_by_word_private_directory_and_leftover_process() {
    use std::os::unix::fs::PermissionsExt;
    let dir = project("off-words");
    let child = dir.join("child.sh");
    fs::write(
        &child,
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && o=$2; shift; done\n\
         cp -Rp \"$(dirname \"$o\")\" \"$(dirname \"$0\")/seen\"\necho note >&2\nsleep 20 &\n\
         printf 'rbcop-fallback-done\\n' > \"$o\"\n",
    )
    .unwrap();
    Command::new("chmod").arg("755").arg(&child).status().unwrap();
    let run = |mode: &str| {
        let mut cmd = command(RBCOP);
        cmd.env("RBCOP_RUBOCOP", &child).env("RBCOP_FALLBACK", mode).args(["--cache", "false"]);
        cmd.current_dir(&dir).stdout(std::process::Stdio::null());
        cmd.output().unwrap()
    };
    for off in ["0", "false", "no", "OFF"] {
        run(off);
        assert!(!dir.join("seen").exists(), "{off}");
    }
    let start = std::time::Instant::now();
    let out = run("1");
    assert!(start.elapsed() < std::time::Duration::from_secs(15), "{:?}", start.elapsed());
    assert!(text(&out.stderr).contains("note"), "{}", text(&out.stderr));
    assert_eq!(fs::metadata(dir.join("seen")).unwrap().permissions().mode() & 0o777, 0o700);
    let _ = fs::remove_dir_all(&dir);
}
