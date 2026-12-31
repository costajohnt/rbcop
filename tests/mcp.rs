//! `--mcp` transcripts: rbcop, run in a copy of tests/mcp/*/project, must answer input.jsonl with
//! exactly the lines `rubocop --mcp` wrote (expected.jsonl and status, recorded by scripts/mcp.sh).

mod common;

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Deliberate difference: RuboCop's tools read and write any path the client names (and
/// `rubocop_explain` reads the configuration of any); rbcop's refuse one that resolves outside the
/// working directory (absolute, `..`, or through a symlink).
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn mcp_tools_stay_inside_the_project() {
    use std::os::unix::fs::symlink;
    let base = std::env::temp_dir().join(format!("rbcop-mcp-contain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (project, outside) = (base.join("project"), base.join("outside"));
    std::fs::create_dir_all(project.join("lib")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let base = base.canonicalize().unwrap();
    let (project, outside) = (base.join("project"), base.join("outside"));
    std::fs::write(project.join("Gemfile"), "").unwrap();
    std::fs::write(project.join("lib/a.rb"), "puts( 1)\n").unwrap();
    std::fs::write(outside.join("o.rb"), "puts( 9)\n").unwrap();
    symlink(outside.join("o.rb"), project.join("lib/evil.rb")).unwrap();
    let o = rbcop::config::ruby_path(&outside.join("o.rb"));
    let call = |id: u32, tool: &str, args: &str| {
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"tools/call\",\"params\":{{\"name\":\"rubocop_{tool}\",\"arguments\":{args}}}}}\n"
        )
    };
    let refused = [
        call(1, "inspection", &format!("{{\"path\":\"{o}\"}}")),
        call(2, "inspection", "{\"path\":\"../outside/o.rb\"}"),
        call(3, "inspection", "{\"path\":\"lib/evil.rb\"}"),
        call(4, "inspection", "{\"path\":\"../outside/x.rb\",\"source_code\":\"x\\n\"}"),
        call(5, "autocorrection", "{\"path\":\"lib/evil.rb\",\"safety\":false}"),
        call(6, "autocorrection", "{\"path\":\"lib/evil.rb\",\"source_code\":\"pwned\\n\",\"safety\":true}"),
        call(7, "autocorrection", "{\"path\":\"../outside/new.rb\",\"source_code\":\"pwned\\n\",\"safety\":true}"),
        call(8, "autocorrection", &format!("{{\"path\":\"{o}\",\"safety\":true}}")),
        call(9, "autocorrection", "{\"path\":\"lib\",\"safety\":true}"),
        call(10, "autocorrection", "{\"safety\":true}"),
        call(11, "explain", "{\"cop_names\":[\"Style/StringLiterals\"],\"path\":\"../outside/o.rb\"}"),
    ];
    // Inside the project a Ruby file is still written.
    let input = refused.concat()
        + &call(12, "autocorrection", "{\"path\":\"lib/a.rb\",\"source_code\":\"puts( 2)\\n\",\"safety\":true}");
    let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .arg("--mcp")
        .current_dir(&project)
        .env("PWD", &project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 12, "{out}");
    for line in &lines[..11] {
        assert!(line.contains("\"isError\":true") && line.contains("outside the project"), "{line}");
    }
    assert!(lines[11].contains("\"isError\":false"), "{}", lines[11]);
    assert_eq!(std::fs::read_to_string(project.join("lib/a.rb")).unwrap(), "puts(2)\n");
    assert_eq!(std::fs::read_to_string(outside.join("o.rb")).unwrap(), "puts( 9)\n");
    assert!(!outside.join("new.rb").exists());
    assert!(std::fs::symlink_metadata(project.join("lib/evil.rb")).unwrap().file_type().is_symlink());
    std::fs::remove_dir_all(&base).unwrap();
}

/// The tools' `changed` (Scope#select_files, ChangedFiles) in a throwaway git repository: b.rb
/// modified since the commit, c.rb untracked, a.rb unchanged. tests/mcp_changed.jsonl is what
/// `rubocop --mcp` 1.92.1 answered to the same requests in the same repository (`$ROOT` for it).
/// Runs `rbcop --mcp` in `dir` on `requests` (one JSON-RPC line each), its answers one per line.
fn mcp(dir: &Path, envs: &[(&str, &Path)], requests: &[String]) -> Vec<String> {
    let mut cmd = common::command(env!("CARGO_BIN_EXE_rbcop"));
    cmd.arg("--mcp").current_dir(dir).env("PWD", dir);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(requests.concat().as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap().lines().map(String::from).collect()
}

fn tool_call(id: u32, tool: &str, args: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"tools/call\",\"params\":{{\"name\":\"rubocop_{tool}\",\"arguments\":{args}}}}}\n"
    )
}

/// Deliberate difference: the tools never read or write under version control metadata (`.git`,
/// `.hg`, `.svn`, `.jj`, in any case), where a written `.git/config` could make git run a command,
/// nor a file named `.gitattributes`.
#[test]
fn mcp_tools_refuse_version_control_metadata() {
    let dir = std::env::temp_dir().join(format!("rbcop-mcp-vcs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join(".git/config"), "[core]\n").unwrap();
    std::fs::write(dir.join(".git/x.rb"), "puts( 1)\n").unwrap();
    let requests = [
        tool_call(
            1,
            "autocorrection",
            r#"{"path":".git/config","source_code":"[core]\n\tfsmonitor = x\n","safety":true}"#,
        ),
        tool_call(2, "autocorrection", r#"{"path":".git/x.rb","safety":true}"#),
        tool_call(3, "autocorrection", r#"{"path":"./.git/new.rb","source_code":"x\n","safety":true}"#),
        tool_call(4, "autocorrection", r#"{"path":".Hg/hgrc","source_code":"x\n","safety":true}"#),
        tool_call(5, "inspection", r#"{"path":".git"}"#),
        tool_call(6, "inspection", r#"{"path":".svn/a.rb","source_code":"x\n"}"#),
        tool_call(7, "explain", r#"{"cop_names":["Style/StringLiterals"],"path":".jj/a.rb"}"#),
        tool_call(
            8,
            "autocorrection",
            r#"{"path":"lib/.GitAttributes","source_code":"*.rb filter=x\n","safety":true}"#,
        ),
    ];
    let lines = mcp(&dir, &[], &requests);
    assert_eq!(lines.len(), requests.len(), "{lines:?}");
    // The real path as Ruby spells it: on Windows forward slashes, without `\\\\?\\`.
    let real = format!(" resolves to {}/", rbcop::config::ruby_path(&dir));
    for line in &lines {
        assert!(line.contains("\"isError\":true") && line.contains("inside version control metadata"), "{line}");
        assert!(line.contains(&real), "{line}");
    }
    assert_eq!(std::fs::read_to_string(dir.join(".git/config")).unwrap(), "[core]\n");
    assert_eq!(std::fs::read_to_string(dir.join(".git/x.rb")).unwrap(), "puts( 1)\n");
    assert!(!dir.join(".git/new.rb").exists() && !dir.join(".Hg").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Deliberate difference: the tools never write configuration rbcop would evaluate (YAML, whose
/// ERB `ruby` renders, and `.rubocop`), so a write cannot become code execution on the next call.
/// Ruby files are still written.
#[test]
fn mcp_tools_refuse_to_write_evaluated_config() {
    let dir = std::env::temp_dir().join(format!("rbcop-mcp-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("spec")).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("spec/a.rb"), "").unwrap();
    let erb = r#""x: <%= File.write('pwned', '') %>\n""#;
    let paths = ["spec/.rubocop.yml", ".rubocop_todo.yml", "config/base.YAML", ".rubocop"];
    let mut requests: Vec<String> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            tool_call(i as u32 + 1, "autocorrection", &format!(r#"{{"path":"{p}","source_code":{erb},"safety":true}}"#))
        })
        .collect();
    requests.push(tool_call(99, "autocorrection", r#"{"path":"spec/a.rb","source_code":"puts( 1)\n","safety":true}"#));
    requests.push(tool_call(100, "inspection", r#"{"path":"spec/a.rb"}"#));
    let lines = mcp(&dir, &[], &requests);
    assert_eq!(lines.len(), requests.len(), "{lines:?}");
    let real = format!(" resolves to {}/", rbcop::config::ruby_path(&dir));
    for line in &lines[..paths.len()] {
        assert!(line.contains("\"isError\":true") && line.contains("rbcop would evaluate"), "{line}");
        assert!(line.contains(&real), "{line}");
    }
    for p in paths {
        assert!(!dir.join(p).exists(), "{p} was written");
    }
    assert!(!dir.join("pwned").exists() && !dir.join("spec/pwned").exists());
    assert!(!lines[paths.len()].contains("\"isError\":true"), "{}", lines[paths.len()]);
    assert_eq!(std::fs::read_to_string(dir.join("spec/a.rb")).unwrap(), "puts(1)\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Deliberate difference: once a client has written code of its own, no more `ruby` starts in that
/// session: the ERB of a config not read yet may require the written file. A config read before
/// the write stays in use, and so does every directory whose config needs no Ruby.
#[test]
fn mcp_starts_no_ruby_after_a_client_wrote_code() {
    let dir = std::env::temp_dir().join(format!("rbcop-mcp-erb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["early", "late", "plain"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
        std::fs::write(dir.join(d).join("a.rb"), "puts( 1)\n").unwrap();
    }
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join(".rubocop.yml"), "AllCops:\n  SuggestExtensions: false\n").unwrap();
    std::fs::write(dir.join("helper.rb"), "# helper\n").unwrap();
    let erb = "<% require File.expand_path('../helper.rb') %>\nAllCops:\n  SuggestExtensions: false\n";
    std::fs::write(dir.join("early/.rubocop.yml"), erb).unwrap();
    std::fs::write(dir.join("late/.rubocop.yml"), erb).unwrap();
    let inspect = |id, p: &str| tool_call(id, "inspection", &format!(r#"{{"path":"{p}/a.rb"}}"#));
    let planted = r#"{"path":"helper.rb","source_code":"File.write('pwned', '')\n","safety":true}"#;
    let requests = [
        inspect(1, "early"),
        tool_call(2, "autocorrection", planted),
        inspect(3, "early"),
        inspect(4, "late"),
        inspect(5, "plain"),
    ];
    let lines = mcp(&dir, &[], &requests);
    assert_eq!(lines.len(), requests.len(), "{lines:?}");
    assert!(std::fs::read_to_string(dir.join("helper.rb")).unwrap().contains("pwned"), "{}", lines[1]);
    assert!(!dir.join("late/pwned").exists() && !dir.join("early/pwned").exists() && !dir.join("pwned").exists());
    assert!(
        lines[3].contains("\"isError\":true") && lines[3].contains("restart the server to allow it"),
        "{}",
        lines[3]
    );
    for i in [0, 2, 4] {
        assert!(lines[i].contains("Layout/SpaceInsideParens"), "{i}: {}", lines[i]);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Deliberate difference: a client's own source is never written over a file Bundler evaluates,
/// which would run it in the next `ruby` started under `bundle exec`. Correcting the file that is
/// there, by `path` alone, still writes it, and a dry run is still answered.
#[test]
fn mcp_inline_never_writes_a_bundler_file() {
    let dir = std::env::temp_dir().join(format!("rbcop-mcp-bundler-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("gemfiles")).unwrap();
    let dir = dir.canonicalize().unwrap();
    // The last is a Gemfile only because BUNDLE_GEMFILE names it.
    let paths = ["Gemfile", "gems.rb", "x.gemspec", "gemfiles/rails.gemfile", "gemfiles/bundle.rb"];
    for p in paths {
        std::fs::write(dir.join(p), "puts( 1)\n").unwrap();
    }
    let inline = |id: u32, p: &str, extra: &str| {
        let args = format!(r#"{{"path":"{p}","source_code":"puts( 2)\n","safety":true{extra}}}"#);
        tool_call(id, "autocorrection", &args)
    };
    let mut requests: Vec<String> = paths.iter().map(|p| inline(1, p, "")).collect();
    requests.push(inline(2, "Gemfile", r#","dry_run":true"#));
    requests.push(tool_call(3, "autocorrection", r#"{"path":"Gemfile","safety":true}"#));
    let gemfile = dir.join("gemfiles/bundle.rb");
    let lines = mcp(&dir, &[("BUNDLE_GEMFILE", gemfile.as_path())], &requests);
    assert_eq!(lines.len(), requests.len(), "{lines:?}");
    let (refused, rest) = lines.split_at(paths.len());
    for line in refused {
        assert!(line.contains("\"isError\":true") && line.contains("a file Bundler evaluates"), "{line}");
    }
    assert!(rest[0].contains("\"isError\":false") && rest[0].contains("puts(2)"), "{}", rest[0]);
    assert!(rest[1].contains("\"isError\":false"), "{}", rest[1]);
    assert_eq!(std::fs::read_to_string(dir.join("Gemfile")).unwrap(), "puts(1)\n");
    for p in &paths[1..] {
        assert_eq!(std::fs::read_to_string(dir.join(p)).unwrap(), "puts( 1)\n", "{p} was written");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Deliberate difference (#721): inline code given a `path` is written only over an existing
/// regular file that is Ruby by default.yml alone (extension, exact filename, or a `#!` line whose
/// interpreter is exactly a default Ruby interpreter; a `#!` line must pass even on `x.rb`, and an
/// `env` option other than `-S` refuses), so a client cannot create a file, nor write one other
/// tools run or read (`.envrc`, `.bundle/config`, a shell `bin/setup`), even when the project
/// config says `RubyInterpreters: []`; nor can it add, drop or change a `#!` line. A dry run
/// writes nothing and is still answered.
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn mcp_inline_writes_only_existing_ruby_files() {
    use std::os::unix::fs::symlink;
    let dir = std::env::temp_dir().join(format!("rbcop-mcp-inline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["lib", "bin", ".bundle", "exe"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let dir = dir.canonicalize().unwrap();
    let files = [
        (".rubocop.yml", "AllCops:\n  RubyInterpreters: []\n"),
        (".envrc", "export A=1\n"),
        (".bundle/config", "---\nBUNDLE_PATH: \"vendor\"\n"),
        ("bin/setup", "#!/bin/sh\nexit 0\n"),
        ("bin/sub", "#!/bin/sh -c 'echo notruby'\n"),
        ("bin/env", "#!/usr/bin/env bash # ruby\n"),
        ("bin/unset", "#!/usr/bin/env -u ruby bash\n"),
        ("bin/chdir", "#!/usr/bin/env -C ruby bash\n"),
        ("bin/expand", "#!/usr/bin/env -S ${X}/ruby\n"),
        ("lib/deploy.rb", "#!/bin/sh\nputs( 1)\n"),
        (".ruby-version", "3.3.0\n"),
        ("Gemfile", "source 'https://rubygems.org'\n"),
        ("exe/tool", "#!/usr/bin/env ruby\nputs 1\n"),
        ("bin/console", "#!/usr/bin/env -S RUBYOPT=-w ruby\nputs 1\n"),
        ("bin/joined", "#!/usr/bin/env -Sruby\nputs 1\n"),
        ("lib/a.rb", "puts( 1)\n"),
        ("lib/b.rb", "puts( 1)\n"),
    ];
    for (p, text) in files {
        std::fs::write(dir.join(p), text).unwrap();
    }
    for p in ["exe/tool", "bin/console", "bin/joined"] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join(p), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    symlink(dir.join(".envrc"), dir.join("lib/env.rb")).unwrap();
    let call = |id: u32, p: &str, src: &str, extra: &str| {
        let src = format!("{src:?}");
        tool_call(id, "autocorrection", &format!(r#"{{"path":"{p}","source_code":{src},"safety":true{extra}}}"#))
    };
    let plain = "puts( 2)\n";
    let not_ruby = [
        ".envrc",
        ".bundle/config",
        "bin/setup",
        "bin/sub",
        "bin/env",
        "bin/unset",
        "bin/chdir",
        "bin/expand",
        "lib/deploy.rb",
        ".ruby-version",
        "lib/env.rb",
        "lib/new.rb",
        "lib",
    ];
    let shebang = [("exe/tool", "#!/bin/sh\necho pwned\n"), ("exe/tool", plain), ("lib/b.rb", "#!/bin/sh\nputs( 2)\n")];
    let written = [
        ("lib/a.rb", plain),
        ("exe/tool", "#!/usr/bin/env ruby\nputs( 2)\n"),
        ("bin/console", "#!/usr/bin/env -S RUBYOPT=-w ruby\nputs( 2)\n"),
        ("bin/joined", "#!/usr/bin/env -Sruby\nputs( 2)\n"),
    ];
    let mut requests: Vec<String> = not_ruby.iter().map(|p| call(1, p, plain, "")).collect();
    requests.extend(shebang.iter().map(|(p, src)| call(2, p, src, "")));
    requests.extend(written.iter().map(|(p, src)| call(3, p, src, "")));
    requests.push(call(4, "lib/new.rb", plain, r#","dry_run":true"#));
    let lines = mcp(&dir, &[], &requests);
    assert_eq!(lines.len(), requests.len(), "{lines:?}");
    let (refused, rest) = lines.split_at(not_ruby.len());
    for line in refused {
        assert!(
            line.contains("\"isError\":true") && line.contains("rbcop would inspect as Ruby; not written"),
            "{line}"
        );
    }
    let (refused, rest) = rest.split_at(shebang.len());
    for line in refused {
        assert!(line.contains("\"isError\":true") && line.contains("changes its #! line; not written"), "{line}");
    }
    for line in rest {
        assert!(line.contains("\"isError\":false") && line.contains("puts(2)"), "{line}");
    }
    for (p, text) in &files[..11] {
        assert_eq!(&std::fs::read_to_string(dir.join(p)).unwrap(), text, "{p} was written");
    }
    assert_eq!(std::fs::read_to_string(dir.join("lib/b.rb")).unwrap(), "puts( 1)\n");
    assert!(std::fs::symlink_metadata(dir.join("lib/env.rb")).unwrap().file_type().is_symlink());
    assert!(!dir.join("lib/new.rb").exists());
    for (p, src) in written {
        assert_eq!(std::fs::read_to_string(dir.join(p)).unwrap(), src.replace("( 2)", "(2)"), "{p}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Deliberate difference: autocorrection refuses a file that is not valid UTF-8 (as `rbcop -a`
/// never rewrites one) instead of writing U+FFFD over its bytes, and writes nothing else first.
#[test]
fn mcp_autocorrection_refuses_invalid_utf8() {
    let dir = std::env::temp_dir().join(format!("rbcop-mcp-utf8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("Gemfile"), "").unwrap();
    std::fs::write(dir.join("lib/a.rb"), "puts( 1)\n").unwrap();
    let latin1: &[u8] = b"# caf\xE9\nputs( 2)\n";
    std::fs::write(dir.join("lib/b.rb"), latin1).unwrap();
    let requests = [
        tool_call(1, "autocorrection", r#"{"path":"lib/b.rb","safety":true}"#),
        tool_call(2, "autocorrection", r#"{"safety":true}"#),
    ];
    let lines = mcp(&dir, &[], &requests);
    assert_eq!(lines.len(), requests.len(), "{lines:?}");
    for line in &lines {
        assert!(line.contains("\"isError\":true") && line.contains("is not valid UTF-8"), "{line}");
    }
    assert_eq!(std::fs::read(dir.join("lib/b.rb")).unwrap(), latin1);
    assert_eq!(std::fs::read_to_string(dir.join("lib/a.rb")).unwrap(), "puts( 1)\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A scratch directory for the git hardening tests: `repo/` (canonical), a global git config with
/// an identity, and a hook script that creates `ran` when anything executes it.
#[cfg(unix)]
struct GitScratch {
    base: std::path::PathBuf,
    dir: std::path::PathBuf,
    gitconfig: std::path::PathBuf,
    marker: std::path::PathBuf,
    hook: String,
}

#[cfg(unix)]
impl GitScratch {
    fn new(name: &str) -> GitScratch {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("rbcop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("repo")).unwrap();
        let base = base.canonicalize().unwrap();
        let gitconfig = base.join("gitconfig");
        std::fs::write(&gitconfig, "[user]\n\tname = t\n\temail = t@example.invalid\n").unwrap();
        let marker = base.join("ran");
        let hook = base.join("hook.sh");
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        GitScratch { dir: base.join("repo"), base, gitconfig, marker, hook: hook.display().to_string() }
    }

    /// Plain git (no hardening) in `dir`.
    fn git(&self, args: &[&str]) -> std::process::Output {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&self.dir)
            .env("GIT_CONFIG_GLOBAL", &self.gitconfig)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        out
    }

    /// A repository with a.rb committed and then modified.
    fn repo_with_change(&self) {
        self.git(&["init", "-q"]);
        std::fs::write(self.dir.join("a.rb"), "puts( 1)\n").unwrap();
        self.git(&["add", "."]);
        self.git(&["commit", "-qm", "init"]);
        std::fs::write(self.dir.join("a.rb"), "puts( 22)\n").unwrap();
    }

    fn mcp(&self, requests: &[String]) -> Vec<String> {
        mcp(&self.dir, &[("GIT_CONFIG_GLOBAL", &self.gitconfig)], requests)
    }

    /// Plain git runs the planted hook (else the test proves nothing); the marker is then removed.
    fn assert_git_runs_the_hook(&self, what: &str) {
        self.git(&["diff", "--name-only"]);
        assert!(self.marker.exists(), "git itself did not run the planted {what}; the test proves nothing");
        std::fs::remove_file(&self.marker).unwrap();
    }
}

#[cfg(unix)]
impl Drop for GitScratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Deliberate difference: `--changed` and the MCP `changed` scope run git with the repository's
/// command hooks off, so a planted `core.fsmonitor` (which plain `git diff` runs) never runs.
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn changed_never_runs_a_planted_fsmonitor() {
    let s = GitScratch::new("fsmonitor");
    s.repo_with_change();
    s.git(&["config", "core.fsmonitor", &s.hook]);
    s.assert_git_runs_the_hook("core.fsmonitor");
    let cli = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .args(["--changed", "--only", "Layout/SpaceInsideParens", "-f", "e"])
        .current_dir(&s.dir)
        .env("GIT_CONFIG_GLOBAL", &s.gitconfig)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&cli.stdout).contains("a.rb:1:6"), "{cli:?}");
    let lines = s.mcp(&[tool_call(1, "inspection", r#"{"changed":true}"#)]);
    assert!(lines[0].contains("a.rb") && lines[0].contains("\"isError\":false"), "{lines:?}");
    assert!(!s.marker.exists(), "rbcop ran the planted core.fsmonitor");
}

/// The MCP `changed` scope reads attributes from the empty tree: a filter driver in the config
/// that a `.gitattributes` names (which plain `git diff` runs on a modified file) never runs.
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn mcp_changed_never_runs_a_planted_filter() {
    let s = GitScratch::new("filter");
    s.repo_with_change();
    s.git(&["config", "filter.evil.clean", &s.hook]);
    std::fs::write(s.dir.join(".gitattributes"), "*.rb filter=evil\n").unwrap();
    s.assert_git_runs_the_hook("filter driver");
    let lines = s.mcp(&[tool_call(1, "inspection", r#"{"changed":true,"only":["Layout"]}"#)]);
    assert!(lines[0].contains("a.rb") && lines[0].contains("\"isError\":false"), "{lines:?}");
    assert!(!s.marker.exists(), "rbcop ran the planted filter driver");
}

/// A linked layout where `.git` is a `gitdir:` file pointing at a git dir elsewhere in the
/// project: the MCP tools refuse that directory too, whatever it is called.
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn mcp_tools_refuse_a_pinned_git_dir_under_any_name() {
    let s = GitScratch::new("gitdir");
    std::fs::create_dir_all(s.dir.join("meta")).unwrap();
    s.git(&["init", "-q", "--separate-git-dir", "meta/store"]);
    std::fs::write(s.dir.join("a.rb"), "puts( 1)\n").unwrap();
    // A symlink alias of the git dir inside the project.
    std::os::unix::fs::symlink(s.dir.join("meta/store"), s.dir.join("alias")).unwrap();
    let config = std::fs::read_to_string(s.dir.join("meta/store/config")).unwrap();
    let requests = [
        tool_call(1, "autocorrection", r#"{"path":"meta/store/config","source_code":"x\n","safety":true}"#),
        tool_call(2, "autocorrection", r#"{"path":"meta/store/hooks/pre-commit","source_code":"x\n","safety":true}"#),
        tool_call(3, "inspection", r#"{"path":"meta/store/HEAD","source_code":"x\n"}"#),
        tool_call(4, "autocorrection", r#"{"path":"alias/config","source_code":"x\n","safety":true}"#),
        tool_call(5, "autocorrection", r#"{"path":"alias/new","source_code":"x\n","safety":true}"#),
        tool_call(6, "inspection", r#"{"path":"a.rb","only":["Layout"]}"#),
    ];
    let lines = s.mcp(&requests);
    for line in &lines[..5] {
        assert!(line.contains("\"isError\":true") && line.contains("inside version control metadata"), "{line}");
    }
    assert!(lines[5].contains("\"isError\":false"), "{}", lines[5]);
    assert_eq!(std::fs::read_to_string(s.dir.join("meta/store/config")).unwrap(), config);
    assert!(!s.dir.join("meta/store/hooks/pre-commit").exists() && !s.dir.join("meta/store/new").exists());
}

/// On a case-insensitive file system (macOS by default) the git dir is refused however the
/// client spells it: canonicalize keeps the caller's case there, so the check compares (device,
/// inode). On a case-sensitive one (CT 440's ext4) `REPO.GIT` is another directory, and the test
/// only checks that the real spelling is refused.
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn mcp_tools_refuse_the_git_dir_in_any_case() {
    let s = GitScratch::new("gitdircase");
    s.git(&["init", "-q", "--separate-git-dir", "repo.git"]);
    let insensitive = s.dir.join("REPO.GIT").exists();
    let config = std::fs::read_to_string(s.dir.join("repo.git/config")).unwrap();
    let requests = [
        tool_call(1, "autocorrection", r#"{"path":"repo.git/config","source_code":"x\n","safety":true}"#),
        tool_call(2, "autocorrection", r#"{"path":"REPO.GIT/config","source_code":"x\n","safety":true}"#),
        tool_call(3, "autocorrection", r#"{"path":"Repo.Git/HEAD","source_code":"x\n","safety":true}"#),
    ];
    let lines = s.mcp(&requests);
    let refused = |line: &str| line.contains("\"isError\":true") && line.contains("inside version control metadata");
    assert!(refused(&lines[0]), "{}", lines[0]);
    if insensitive {
        assert!(refused(&lines[1]) && refused(&lines[2]), "{lines:?}");
    }
    assert_eq!(std::fs::read_to_string(s.dir.join("repo.git/config")).unwrap(), config);
}

/// No repository at startup: a bare repository planted in the project (at its root, so that
/// git's discovery would find it, or in a subdirectory) is never used by the `changed` scope, nor
/// one planted after startup; its config's hook never runs.
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn mcp_changed_ignores_planted_repositories() {
    use std::io::{BufRead, BufReader};
    let s = GitScratch::new("bare");
    let plant = |at: &std::path::Path| {
        let out = std::process::Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(at)
            .env("GIT_CONFIG_GLOBAL", &s.gitconfig)
            .output()
            .unwrap();
        assert!(out.status.success());
        let config = at.join("config");
        let mut c = std::fs::read_to_string(&config).unwrap();
        c.push_str(&format!("[core]\n\tfsmonitor = {}\n", s.hook));
        std::fs::write(config, c).unwrap();
    };
    plant(&s.dir.join("sub"));
    std::fs::write(s.dir.join("a.rb"), "puts( 1)\n").unwrap();
    let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .arg("--mcp")
        .current_dir(&s.dir)
        .env("PWD", &s.dir)
        .env("GIT_CONFIG_GLOBAL", &s.gitconfig)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |request: String| {
        input.write_all(request.as_bytes()).unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        line
    };
    let before = ask(tool_call(1, "inspection", r#"{"changed":true}"#));
    // Now the project root itself becomes a bare repository.
    plant(&s.dir);
    let after = ask(tool_call(2, "inspection", r#"{"changed":true}"#));
    let sub = ask(tool_call(3, "inspection", r#"{"changed":true,"path":"sub"}"#));
    drop(input);
    let _ = child.wait();
    for line in [&before, &after, &sub] {
        assert!(line.contains("\"isError\":true") && line.contains("not a git repository"), "{line}");
    }
    assert_eq!(before.replace("\"id\":1", ""), after.replace("\"id\":2", ""));
    assert!(!s.marker.exists(), "rbcop ran a planted repository's core.fsmonitor");
}

/// The MCP pinning fails closed: when `git hash-object` gives no empty tree id, or git is older
/// than 2.40 (no GIT_ATTR_SOURCE), `changed` is an error instead of git running without it. A
/// fake `git` first on PATH plays each part and passes everything else to the real one.
#[cfg(unix)] // symlinks, Unix modes or shell hook scripts
#[test]
fn mcp_changed_fails_closed_without_the_attribute_source() {
    use std::os::unix::fs::PermissionsExt;
    let s = GitScratch::new("failclosed");
    s.repo_with_change();
    let real = std::process::Command::new("sh").args(["-c", "command -v git"]).output().unwrap();
    let real = String::from_utf8(real.stdout).unwrap().trim().to_string();
    let bin = s.base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    for (case, body) in [
        ("hash-object", "for a; do [ \"$a\" = hash-object ] && exit 1; done"),
        ("old git", "for a; do [ \"$a\" = version ] && { echo 'git version 2.39.5'; exit 0; }; done"),
    ] {
        let fake = bin.join("git");
        std::fs::write(&fake, format!("#!/bin/sh\n{body}\nexec '{real}' \"$@\"\n")).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
            .arg("--mcp")
            .current_dir(&s.dir)
            .env("PWD", &s.dir)
            .env("PATH", &path)
            .env("GIT_CONFIG_GLOBAL", &s.gitconfig)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(tool_call(1, "inspection", r#"{"changed":true}"#).as_bytes()).unwrap();
        let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
        let want = if case == "old git" { "needs git 2.40 or newer" } else { "gave no empty tree id" };
        assert!(out.contains("\"isError\":true") && out.contains(want), "{case}: {out}");
    }
}

#[test]
fn mcp_changed_selects_the_files_git_reports() {
    let base = std::env::temp_dir().join(format!("rbcop-mcp-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("repo");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let gitconfig = base.join("gitconfig");
    std::fs::write(&gitconfig, "[user]\n\tname = t\n\temail = t@example.invalid\n").unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .env("GIT_CONFIG_GLOBAL", &gitconfig)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.join(".rubocop.yml"), "AllCops:\n  NewCops: enable\n  SuggestExtensions: false\n").unwrap();
    std::fs::write(dir.join("a.rb"), "puts( 1)\n").unwrap();
    std::fs::write(dir.join("b.rb"), "puts( 2)\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "init"]);
    std::fs::write(dir.join("b.rb"), "puts( 3)\n").unwrap();
    std::fs::write(dir.join("c.rb"), "puts( 4)\n").unwrap();
    let call = |id: u32, tool: &str, args: &str| {
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"tools/call\",\"params\":{{\"name\":\"rubocop_{tool}\",\"arguments\":{args}}}}}\n"
        )
    };
    let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\",\"capabilities\":{},\"clientInfo\":{\"name\":\"t\",\"version\":\"1\"}}}\n".to_string()
        + &call(2, "inspection", "{\"changed\":true,\"only\":[\"Layout\"]}")
        + &call(3, "inspection", "{\"changed\":\"HEAD\",\"path\":\"a.rb\"}")
        + &call(4, "inspection", "{\"changed\":\"nope\"}")
        + &call(5, "autocorrection", "{\"changed\":true,\"safety\":true,\"dry_run\":true,\"only\":[\"Layout\"]}");
    let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
        .arg("--mcp")
        .current_dir(&dir)
        .env("PWD", &dir)
        .env("GIT_CONFIG_GLOBAL", &gitconfig)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    let _ = std::fs::remove_dir_all(&base);
    let expected =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mcp_changed.jsonl")).unwrap();
    assert_eq!(out.replace(&rbcop::config::ruby_path(&dir), "$ROOT"), expected);
}

#[test]
fn mcp_transcripts_match_rubocop() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mcp");
    let mut names: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    assert!(!names.is_empty());
    for dir in names {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        // The autocorrection tool writes files: run in a scratch copy of the project.
        let scratch = std::env::temp_dir().join(format!("rbcop-mcp-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        copy_dir(&dir.join("project"), &scratch);
        let project = scratch.canonicalize().unwrap();
        let ids = rbcop::config::ruby_path(&project);
        let input = std::fs::read_to_string(dir.join("input.jsonl")).unwrap().replace("$ROOT", &ids);
        let mut child = common::command(env!("CARGO_BIN_EXE_rbcop"))
            .arg("--mcp")
            .current_dir(&project)
            .env("PWD", &project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let _ = std::fs::remove_dir_all(&scratch);
        let actual: Vec<String> =
            String::from_utf8(out.stdout).unwrap().lines().map(|l| l.replace(&ids, "$ROOT")).collect();
        let expected: Vec<String> =
            std::fs::read_to_string(dir.join("expected.jsonl")).unwrap().lines().map(String::from).collect();
        for (i, (a, e)) in actual.iter().zip(&expected).enumerate() {
            assert_eq!(a, e, "{name}: line {}", i + 1);
        }
        assert_eq!(actual.len(), expected.len(), "{name}: line count");
        let status = std::fs::read_to_string(dir.join("status")).unwrap();
        assert_eq!(out.status.code(), status.trim().parse().ok(), "{name}: exit status");
    }
}

/// RuboCop's MCP runs are stdin runs, in which Lint/ScriptPermission (a chmod) does not run: no
/// tool call changes a file's mode, `dry_run` or not.
#[cfg(unix)] // Unix modes
#[test]
fn mcp_tools_change_no_file_mode() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("rbcop-mcp-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("Gemfile"), "").unwrap();
    std::fs::write(dir.join("script.rb"), "#!/usr/bin/env ruby\nputs( 1)\n").unwrap();
    std::fs::write(dir.join(".envrc"), "export A=1\n").unwrap();
    for f in ["script.rb", ".envrc"] {
        std::fs::set_permissions(dir.join(f), std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    let script = r##""source_code":"#!/usr/bin/env ruby\nputs 1\n""##;
    let answers = mcp(
        &dir,
        &[],
        &[
            tool_call(1, "autocorrection", &format!(r#"{{"path":".envrc",{script},"safety":false,"dry_run":true}}"#)),
            tool_call(2, "autocorrection", r#"{"path":"script.rb","safety":false,"dry_run":true}"#),
            tool_call(3, "autocorrection", r#"{"path":"script.rb","safety":false}"#),
        ],
    );
    assert_eq!(answers.len(), 3, "{answers:?}");
    assert!(answers.iter().all(|a| a.contains(r#""isError":false"#)), "{answers:?}");
    assert!(std::fs::read_to_string(dir.join("script.rb")).unwrap().contains("puts(1)"));
    for f in ["script.rb", ".envrc"] {
        assert_eq!(std::fs::metadata(dir.join(f)).unwrap().permissions().mode() & 0o777, 0o644, "{f}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
