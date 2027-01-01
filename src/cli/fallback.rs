//! Cops rbcop cannot run (plugin cops it does not implement, cops from `require:`d Ruby files):
//! a RuboCop subprocess that runs exactly those cops, whose offenses are merged into rbcop's report,
//! when a RuboCop is found (`rubocop`); else, or under RBCOP_FALLBACK=0, a notice on stderr.

use super::serve::Json;
use rbcop::autocorrect::Mode;
use rbcop::config::{Options, Resolved};
use rbcop::cop::{Offense, Severity};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

const FORMATTER: &str = include_str!("../fallback_formatter.rb");
const SERVER: &str = include_str!("../fallback_server.rb");

/// Loaded through RUBYOPT before RuboCop: the child reads no `.rubocop` arguments file (the prepend
/// on the singleton class outlives RuboCop's own `def self.read_as_arguments`). In its place come the
/// NUL-separated arguments of the file RBCOP_FALLBACK_ARGS names, if any, after the command's own.
const PRELOAD: &str = r#"module RuboCop
  class ArgumentsFile
    singleton_class.prepend(Module.new do
      def read_as_arguments
        file = ENV.fetch('RBCOP_FALLBACK_ARGS', nil) or return []
        (@rbcop_arguments ||= ARGV.shift(ARGV.size) + File.binread(file).split("\0").each { |a| a.force_encoding('UTF-8') }).dup
      end
    end)
  end
end
"#;

/// The most the child gets as command-line arguments; a longer list goes through a file.
const ARGV_BYTES: usize = 256 << 10;

/// The RuboCop command the fallback runs, or None when it does not run. RBCOP_FALLBACK=0 turns it
/// off; otherwise `RBCOP_RUBOCOP` when set, else `bundle exec rubocop` when the bundle locks the
/// rubocop gem, else `rubocop` when it is on PATH. RBCOP_FALLBACK=1 runs `rubocop` even when none
/// was found (and fails if it cannot start). Called only once something needs RuboCop, so a project
/// that needs nothing never looks. In an editor or server context (`editor_context`) only
/// RBCOP_FALLBACK=1 runs it. Never under --no-ruby, whatever RBCOP_FALLBACK says.
pub fn rubocop() -> Option<String> {
    if rbcop::no_ruby::on() {
        return None;
    }
    if turned_off() || (!forced() && EDITOR.load(Relaxed)) {
        return None;
    }
    if let Some(cmd) = std::env::var("RBCOP_RUBOCOP").ok().filter(|v| !v.trim().is_empty()) {
        return Some(cmd);
    }
    if bundle_has_rubocop() && on_path("bundle") {
        return Some("bundle exec rubocop".into());
    }
    (forced() || on_path("rubocop")).then(|| "rubocop".into())
}

/// RBCOP_FALLBACK=1.
pub fn forced() -> bool {
    std::env::var_os("RBCOP_FALLBACK").is_some_and(|v| v == "1")
}

/// RBCOP_FALLBACK=0, or `false`, `no` or `off` (as RBCOP_NO_RUBY reads them). Set but empty is unset.
fn turned_off() -> bool {
    std::env::var_os("RBCOP_FALLBACK").is_some_and(|v| !v.is_empty() && rbcop::no_ruby::says_off(&v))
}

static EDITOR: AtomicBool = AtomicBool::new(false);
static ANNOUNCED: AtomicBool = AtomicBool::new(false);
static ERRORED: AtomicBool = AtomicBool::new(false);

/// A cop the RuboCop child ran raised an error (its Runner#errors): the run fails, as
/// ExecuteRunner#runner_status.
pub fn errored() -> bool {
    ERRORED.load(Relaxed)
}

/// The run comes from an editor or a server (`editor_context` in src/cli/mod.rs): no RuboCop unless
/// RBCOP_FALLBACK=1.
pub fn editor_context() {
    EDITOR.store(true, Relaxed);
}

/// Once per run, unless RBCOP_FALLBACK=1 asked for it: which RuboCop runs the project's Ruby.
pub fn announce(program: &str, what: &str) {
    if !forced() && !ANNOUNCED.swap(true, Relaxed) {
        eprintln!("rbcop: running {program} for {what}; set RBCOP_FALLBACK=0 to skip RuboCop");
    }
}

/// The notice's second line when no RuboCop was found; None under RBCOP_FALLBACK=0, --no-ruby or
/// in an editor.
pub fn missing() -> Option<&'static str> {
    (!turned_off() && !EDITOR.load(Relaxed) && !rbcop::no_ruby::on()).then_some(
        "rbcop: RuboCop runs them when one is found: add the rubocop gem to the bundle, put rubocop on PATH, or \
         set RBCOP_RUBOCOP",
    )
}

/// Bundler's Gemfile lookup (BUNDLE_GEMFILE, else Gemfile or gems.rb in the working directory or a
/// parent): the text of its lockfile.
fn bundle_lockfile() -> Option<String> {
    let gemfile = match std::env::var_os("BUNDLE_GEMFILE").filter(|v| !v.is_empty()) {
        Some(g) => Some(PathBuf::from(g)),
        None => std::env::current_dir()
            .ok()
            .and_then(|cwd| cwd.ancestors().flat_map(|d| [d.join("Gemfile"), d.join("gems.rb")]).find(|p| p.is_file())),
    };
    let gemfile = gemfile?;
    let lock = if gemfile.file_name().is_some_and(|n| n == "gems.rb") {
        gemfile.with_file_name("gems.locked")
    } else {
        PathBuf::from(format!("{}.lock", gemfile.display()))
    };
    std::fs::read_to_string(lock).ok()
}

/// Whether the bundle has the rubocop gem among its specs.
fn bundle_has_rubocop() -> bool {
    bundle_lockfile().is_some_and(|t| t.lines().any(|l| l.starts_with("    rubocop (")))
}

/// Deliberate difference: one line on stderr when the bundle has other versions of RuboCop or of the
/// loaded native plugins than rbcop implements, since offenses can then differ from that RuboCop's.
/// Not in an editor or server context, nor with RBCOP_VERSION_NOTICE=0 (or `false`, `no`, `off`).
pub fn version_notice(store: &rbcop::config::Store) {
    let off = std::env::var_os("RBCOP_VERSION_NOTICE").is_some_and(|v| !v.is_empty() && rbcop::no_ruby::says_off(&v));
    if off || EDITOR.load(Relaxed) {
        return;
    }
    let Some(lock) = bundle_lockfile() else { return };
    let gems: Vec<String> = store
        .version_differences(&lock)
        .into_iter()
        .map(|(gem, theirs, ours)| format!("{gem} {theirs} (rbcop implements {ours})"))
        .collect();
    if !gems.is_empty() {
        eprintln!(
            "rbcop: the lockfile has {}: offenses can differ; set RBCOP_VERSION_NOTICE=0 to hide this",
            gems.join(", ")
        );
    }
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| {
            let f = d.join(name);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                f.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            }
            #[cfg(not(unix))]
            WINDOWS_EXTENSIONS.iter().any(|ext| f.with_file_name(format!("{name}{ext}")).is_file())
        })
    })
}

/// What a bare command name runs as on Windows: RubyGems installs `rubocop`, `bundle` and `ruby`
/// as `.bat`/`.cmd` shims, which Command only finds by their full name.
#[cfg(not(unix))]
const WINDOWS_EXTENSIONS: &[&str] = &["", ".exe", ".bat", ".cmd"];

/// The program to spawn for `bin`: itself on Unix; on Windows, a bare name resolved on PATH with
/// its extension (`rubocop` -> `C:\Ruby\bin\rubocop.bat`).
pub fn resolve_program(bin: &str) -> std::ffi::OsString {
    #[cfg(not(unix))]
    if !bin.contains(['/', '\\']) && std::path::Path::new(bin).extension().is_none() {
        let found = std::env::var_os("PATH").and_then(|p| {
            std::env::split_paths(&p).find_map(|d| {
                WINDOWS_EXTENSIONS[1..].iter().map(|ext| d.join(format!("{bin}{ext}"))).find(|f| f.is_file())
            })
        });
        if let Some(f) = found {
            return f.into_os_string();
        }
    }
    bin.into()
}

/// Hands the whole run to RuboCop, for Ruby code rbcop cannot load (`-r`/`--require`, `--plugin`,
/// a custom formatter class): the same arguments, standard streams and exit status.
pub fn delegate(program: &str, args: &[String]) -> u8 {
    let mut words = program.split_whitespace();
    let Some(bin) = words.next() else { return 2 };
    let mut cmd = Command::new(resolve_program(bin));
    cmd.args(words).args(args);
    #[cfg(unix)]
    let e = {
        use std::os::unix::process::CommandExt;
        cmd.exec()
    };
    #[cfg(not(unix))]
    let e = match cmd.status() {
        Ok(s) => return s.code().map_or(2, |c| c as u8),
        Err(e) => e,
    };
    eprintln!("rbcop: cannot run {program}: {e}");
    2
}

/// The cops rbcop runs itself. A cop whose class a `require:`d local file defines or reopens is not
/// among them (#801).
pub fn native() -> Vec<&'static str> {
    let own = rbcop::plugin::cops().iter().map(|c| c.name);
    own.filter(|n| !rbcop::helpers::cop_registry::is_custom(n)).chain(["Lint/Syntax"]).collect()
}

/// RuboCop's --except rejects a native plugin's cops when that plugin is not loaded: only the cops of
/// `names` some resolved config has an entry for (a plugin's entries come with its default.yml).
pub fn known<'c>(names: Vec<&'static str>, configs: impl IntoIterator<Item = &'c Resolved>) -> Vec<&'static str> {
    let known: HashSet<&str> = configs.into_iter().flat_map(|c| c.hash.0.iter().map(|(k, _)| k.as_str())).collect();
    names.into_iter().filter(|&n| n == "Lint/Syntax" || known.contains(n)).collect()
}

/// Registered cops (Registry.global, a plugin's cops with or without a default.yml entry) enabled
/// and selected in any of `configs` that rbcop does not implement. Custom cops are counted as
/// required code.
pub fn unimplemented<'c>(
    configs: impl IntoIterator<Item = &'c Resolved>,
    implemented: &HashSet<&str>,
    selected: impl Fn(&str, &Resolved) -> bool,
) -> BTreeSet<String> {
    let registry = rbcop::helpers::cop_registry::REGISTRY.to_vec();
    let mut out = BTreeSet::new();
    for cfg in configs {
        for &name in &registry {
            if !implemented.contains(name)
                && !rbcop::helpers::cop_registry::is_custom(name)
                && !out.contains(name)
                && selected(name, cfg)
                && cfg.cop_enabled(name)
            {
                out.insert(name.to_string());
            }
        }
    }
    out
}

/// `rbcop: not running 3 cops it does not implement (Rails: 2, RSpec: 1); set RBCOP_FALLBACK=1 ...`
pub fn notice(what: &str, diff: bool) -> String {
    let hint = if rbcop::no_ruby::on() {
        "--no-ruby keeps RuboCop from running them"
    } else if diff {
        "--diff keeps RuboCop from running them"
    } else {
        "set RBCOP_FALLBACK=1 to run them with RuboCop"
    };
    format!("rbcop: not running {what}; {hint}")
}

/// `3 cops it does not implement (Rails: 2, RSpec: 1) or cops from Ruby code the config requires`
pub fn what(skipped: &BTreeSet<String>, required_code: bool, copless_plugins: &[&str]) -> String {
    let mut parts = Vec::new();
    if !skipped.is_empty() {
        let mut depts: BTreeMap<&str, usize> = BTreeMap::new();
        for cop in skipped {
            *depts.entry(cop.rsplit_once('/').map_or("", |(d, _)| d)).or_default() += 1;
        }
        let depts: Vec<String> = depts.iter().map(|(d, n)| format!("{d}: {n}")).collect();
        let n = skipped.len();
        parts.push(format!("{n} cop{} it does not implement ({})", if n == 1 { "" } else { "s" }, depts.join(", ")));
    }
    if required_code {
        parts.push("cops from Ruby code the config requires".into());
    }
    if !copless_plugins.is_empty() {
        let s = if copless_plugins.len() == 1 { "" } else { "s" };
        parts.push(format!("the Ruby code of plugin{s} {}", copless_plugins.join(", ")));
    }
    parts.join(" or ")
}

/// What a child run reports.
#[derive(Default)]
pub struct Found {
    /// Its offenses by file.
    pub offenses: HashMap<PathBuf, Vec<Offense>>,
    /// The files a cop raised an error or a warning on (Runner#save_in_cache keeps nothing then).
    pub uncached: HashSet<PathBuf>,
    /// What it told rbcop before inspecting any file (`Cached`).
    pub loaded: Option<Loaded>,
    /// With `--stdin` and -a/-A: the source as RuboCop corrected it.
    pub stdin: Option<Vec<u8>>,
}

/// What the child's offenses depend on besides each file and its config.
pub struct Loaded {
    /// The digest of the Ruby files it has loaded: each path and its contents, as
    /// ResultCache.source_checksum reads them.
    digest: String,
    /// The files whose offenses may be kept, each with the checksum of its cops' external
    /// dependencies (Team#external_dependency_checksum; empty when no cop declares one).
    checksums: HashMap<PathBuf, String>,
}

impl Loaded {
    /// The part of `file`'s cache key that is the child's; None: its offenses are not kept.
    pub fn key(&self, file: &Path) -> Option<String> {
        self.checksums.get(file).map(|sum| format!("{}|{sum}", self.digest))
    }
}

/// With rbcop's result cache, the child says what its offenses depend on before inspecting any
/// file: called with that, it returns the files whose offenses rbcop has cached, which the child
/// skips.
pub type Cached<'a> = &'a dyn Fn(&Loaded) -> HashSet<PathBuf>;

/// The digest of the Ruby files listed in `list` (one per line): each path with its contents (a
/// feature without a readable file, as such).
fn loaded_digest(list: &str) -> String {
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    for f in list.lines() {
        h.update(f.as_bytes());
        match std::fs::read(f) {
            Ok(b) => {
                h.update(&(b.len() as u64).to_le_bytes());
                h.update(&b);
            }
            Err(_) => h.update(b"\0missing"),
        }
        h.update(b"\0");
    }
    format!("{:032x}", h.digest128())
}

/// The `path<TAB>checksum` lines of the formatter's `started`.
fn parse_checksums(text: &str) -> HashMap<PathBuf, String> {
    let lines = text.lines().filter_map(|l| l.split_once('\t'));
    lines.map(|(path, sum)| (PathBuf::from(unescape(path)), sum.to_string())).collect()
}

/// The line the child writes to stderr once `loaded` and `checksums` are in place (the formatter's
/// `started`).
const LOADED: &[u8] = b"\x1Erbcop-fallback-loaded\n";

/// What the RuboCop subprocess needs from the command line.
#[derive(Clone, Copy)]
pub struct Child<'a> {
    /// The RuboCop command (`rubocop()`).
    pub program: &'a str,
    /// What it runs, for `announce` (`what()`).
    pub what: &'a str,
    pub opts: &'a Options,
    pub except: &'a [String],
    pub only_guide: bool,
    pub force_exclusion: bool,
    pub autocorrect: Option<Mode>,
    /// The `--stdin` source; `files` is then its one path.
    pub stdin: Option<&'a [u8]>,
    /// RuboCop's worker processes may inspect the files: not under --no-parallel (#831).
    pub parallel: bool,
    /// Where corrections may be written (autocorrect::write_roots).
    pub roots: &'a [PathBuf],
}

/// Runs RuboCop (`c.program`) on `files` with every cop rbcop implements excluded (the child
/// itself skips the files none of its cops may inspect, and those `cached` names), and returns
/// what it reports (`Found`). With `implemented` empty RuboCop runs every cop,
/// Lint/Syntax included: the files rbcop leaves wholly to it (Store::copless_plugin_file). Under -a/-A RuboCop corrects (and writes) first, so
/// rbcop then inspects the result; each of its offenses refers to the source of the correction round
/// that found it (`Offense::source`).
///
/// Deliberate difference: RuboCop would write a file that resolves outside the project (`c.roots`)
/// through its symlink, so those files go to a child without -a/-A.
pub fn run(
    files: &[PathBuf],
    cwd: &Path,
    implemented: &[&str],
    c: Child,
    cached: Option<Cached>,
) -> Result<Found, String> {
    if c.autocorrect.is_none() || c.stdin.is_some() {
        return run_child(files, cwd, implemented, c, cached);
    }
    let (outside, inside): (Vec<PathBuf>, Vec<PathBuf>) =
        files.iter().cloned().partition(|p| resolves_outside(p, c.roots).is_some());
    let mut found = run_child(&inside, cwd, implemented, c, cached)?;
    let rest = run_child(&outside, cwd, implemented, Child { autocorrect: None, ..c }, None)?;
    found.offenses.extend(rest.offenses);
    found.uncached.extend(rest.uncached);
    Ok(found)
}

/// Where `path` really is, when that is outside every one of `roots`.
pub fn resolves_outside(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok().filter(|real| rbcop::autocorrect::outside_roots(real, roots))
}

/// One RuboCop process for `run`.
fn run_child(
    files: &[PathBuf],
    cwd: &Path,
    implemented: &[&str],
    c: Child,
    cached: Option<Cached>,
) -> Result<Found, String> {
    let mut found = Found::default();
    if files.is_empty() {
        return Ok(found);
    }
    let program = c.program;
    announce(program, c.what);
    // Lint/Syntax cannot be excluded; the formatter drops its offenses.
    let except: Vec<&str> = implemented
        .iter()
        .copied()
        .filter(|&n| n != "Lint/Syntax")
        .chain(c.except.iter().map(String::as_str))
        .collect();
    let Setup { dir, formatter, mut cmd, mut args } = setup(&c, cwd, FORMATTER)?;
    // The offenses go to a file: what cops print themselves (rubocop-require_tools' notes) reaches
    // stdout as it would from RuboCop.
    let report = dir.0.join("offenses");
    // RuboCop inspects in parallel only with its result cache on (#831), also when rbcop's is off:
    // the child's lives in this run's directory, so it is always cold (no cached offenses come
    // back) and removed with it. RUBOCOP_CACHE_ROOT wins over the config's CacheRootDirectory;
    // resolved, as ResultCache#symlink_protection_triggered? warns about a symlink in it (macOS's
    // /var).
    // Not on Windows, whose Ruby cannot fork.
    if c.parallel && c.stdin.is_none() && files.len() > 1 && !cfg!(windows) {
        let root = std::fs::canonicalize(&dir.0).unwrap_or_else(|_| dir.0.clone());
        args.push("--parallel".into());
        cmd.env("RUBOCOP_CACHE_ROOT", root.join("cache"));
    } else {
        args.extend(["--cache", "false"].map(Into::into));
    }
    args.extend(["--require".into(), formatter.into(), "--format".into(), "RbcopFallbackFormatter".into()]);
    args.extend(["--out".into(), report.clone().into()]);
    if !except.is_empty() {
        args.extend(["--except".into(), except.join(",").into()]);
        cmd.env("RBCOP_FALLBACK_EXCEPT", c.except.join(","));
    }
    if implemented.is_empty() {
        cmd.env("RBCOP_FALLBACK_SYNTAX", "1");
    }
    // The handshake's answer goes to the child's fd 3, so its stdin stays RuboCop's.
    #[cfg(not(unix))]
    let answer: Option<(std::io::PipeReader, std::io::PipeWriter)> = {
        // shortcut: the cache handshake passes a pipe as the child's fd 3, which Windows has no
        // equivalent for here; the child runs without it (no fallback result cache on Windows).
        let _ = &cached;
        None
    };
    #[cfg(unix)]
    let answer = match cached {
        Some(_) => {
            let (read, write) = std::io::pipe().map_err(|e| format!("rbcop: RBCOP_FALLBACK: {e}"))?;
            let fd = std::os::fd::AsRawFd::as_raw_fd(&read);
            // SAFETY: dup2 and fcntl are async-signal-safe. dup2 leaves an fd that already is 3
            // as it is (close-on-exec, as std::io::pipe makes it), so that one is cleared instead.
            unsafe {
                std::os::unix::process::CommandExt::pre_exec(&mut cmd, move || {
                    let r = if fd == 3 { libc::fcntl(3, libc::F_SETFD, 0) } else { libc::dup2(fd, 3) };
                    if r == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
                });
            }
            cmd.env("RBCOP_FALLBACK_HANDSHAKE", &dir.0);
            Some((read, write))
        }
        None => None,
    };
    // With --stdin, RuboCop reads the same source on its stdin; under -a/-A the formatter file
    // writes the corrected source to `stdin` rather than printing it.
    let stdin_out = dir.0.join("stdin");
    match c.stdin {
        Some(_) => {
            args.push("--stdin".into());
            cmd.stdin(Stdio::piped()).env("RBCOP_FALLBACK_STDIN", &stdin_out);
        }
        None => args.push("--".into()),
    }
    args.extend(files.iter().map(Into::into));
    pass_args(&mut cmd, &args, &dir)?;
    // Its stderr is passed on once it exits, without the handshake's line.
    let mut child = cmd
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("rbcop: RBCOP_FALLBACK: cannot run {program}: {e}"))?;
    // Written from a thread, so a child that reads it late (or never) does not block rbcop.
    let feeder = child.stdin.take().zip(c.stdin.map(<[u8]>::to_vec)).map(|(mut pipe, text)| {
        std::thread::spawn(move || {
            let _ = std::io::Write::write_all(&mut pipe, &text);
        })
    });
    let mut answer = answer.map(|(read, write)| {
        drop(read);
        write
    });
    let mut pipe = child.stderr.take().expect("piped");
    let (ready, at_loaded) = std::sync::mpsc::channel();
    let err = Arc::new(Mutex::new(Vec::new()));
    let (closed, at_closed) = std::sync::mpsc::channel::<()>();
    let written = Arc::clone(&err);
    std::thread::spawn(move || {
        use std::io::Read;
        let _closed = closed;
        let mut buf = [0; 1 << 14];
        let mut told = false;
        while let Ok(n @ 1..) = pipe.read(&mut buf) {
            let mut err = written.lock().unwrap_or_else(|e| e.into_inner());
            err.extend_from_slice(&buf[..n]);
            if !told && let Some(at) = err.windows(LOADED.len()).position(|w| w == LOADED) {
                err.drain(at..at + LOADED.len());
                told = true;
                let _ = ready.send(());
            }
        }
    });
    // The child stops after `loaded` until it reads the cached files (to the end of fd 3); a
    // child that ends before (a config error) never says it is ready.
    if let Some(cached) = cached
        && at_loaded.recv().is_ok()
        && let Ok(list) = std::fs::read_to_string(dir.0.join("loaded"))
        && let Ok(checksums) = std::fs::read(dir.0.join("checksums"))
    {
        let checksums = parse_checksums(&String::from_utf8_lossy(&checksums));
        let loaded = Loaded { digest: loaded_digest(&list), checksums };
        let skip = cached(&loaded);
        found.loaded = Some(loaded);
        if let Some(mut write) = answer.take() {
            let mut text = String::new();
            for p in &skip {
                text.push_str(&format!("{}\n", p.display()));
            }
            let _ = std::io::Write::write_all(&mut write, text.as_bytes());
        }
    }
    drop(answer);
    let status = child.wait();
    if let Some(feeder) = feeder {
        let _ = feeder.join();
    }
    // Until its stderr ends, but not for a process it left running with it.
    let _ = at_closed.recv_timeout(std::time::Duration::from_secs(1));
    let err = std::mem::take(&mut *err.lock().unwrap_or_else(|e| e.into_inner()));
    let _ = std::io::Write::write_all(&mut std::io::stderr(), &err);
    let report = std::fs::read(&report).unwrap_or_default();
    found.stdin = std::fs::read(&stdin_out).ok();
    drop(dir);
    let status = status.map_err(|e| format!("rbcop: RBCOP_FALLBACK: cannot run {program}: {e}"))?;
    // 0: no offenses, 1: offenses; anything else is RuboCop failing (its stderr was passed through).
    // The formatter's last line tells a run from a wrapper failing with 1 (an rbenv shim with the
    // project's Ruby missing, `bundle exec` outside an installed bundle).
    // Ruby on Windows ends lines with CRLF.
    let report = String::from_utf8_lossy(&report).replace("\r\n", "\n");
    let body = report.strip_suffix("rbcop-fallback-done\n");
    let (true, Some(body)) = (matches!(status.code(), Some(0 | 1)), body) else {
        return Err(format!(
            "rbcop: RBCOP_FALLBACK: {program} failed ({status}); set RBCOP_FALLBACK=0 to skip the cops rbcop cannot run"
        ));
    };
    parse_report(body, program, &mut found)?;
    Ok(found)
}

/// A directory removed when dropped.
struct Remove(PathBuf);

impl Drop for Remove {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The RuboCop command with rbcop's Ruby files preloaded and the options that decide what its
/// configuration says: `run` and `Server` add their own.
struct Setup {
    /// Holds the Ruby files; the child needs it until they are loaded.
    dir: Remove,
    formatter: PathBuf,
    cmd: Command,
    args: Vec<std::ffi::OsString>,
}

fn setup(c: &Child, cwd: &Path, formatter: &str) -> Result<Setup, String> {
    let mut words = c.program.split_whitespace();
    let Some(bin) = words.next() else { return Err("rbcop: RBCOP_RUBOCOP is empty".into()) };
    // A fresh directory (create_dir fails if it exists) so nothing else in the temp dir can choose
    // the Ruby that runs.
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("rbcop-fallback-{}-{nanos}", std::process::id()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    // It gets a copy of the project's source.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir).map_err(|e| format!("rbcop: RBCOP_FALLBACK: {}: {e}", dir.display()))?;
    let dir = Remove(dir);
    let write = |name: &str, text: &str| -> Result<PathBuf, String> {
        let path = dir.0.join(name);
        std::fs::write(&path, text).map_err(|e| format!("rbcop: RBCOP_FALLBACK: {}: {e}", path.display()))?;
        Ok(path)
    };
    let fmt = write("formatter.rb", formatter)?;
    let mut pre = write("preload.rb", PRELOAD)?.display().to_string();
    // RUBYOPT is split on whitespace, with no quoting: a temp directory whose path has some (a
    // Windows user name) goes to RUBYLIB, and the file is required by name from there.
    let mut rubylib = None;
    if pre.contains(char::is_whitespace) {
        let lib = dir.0.join("lib");
        pre = "rbcop_fallback_preload".into();
        std::fs::create_dir(&lib).map_err(|e| format!("rbcop: RBCOP_FALLBACK: {}: {e}", lib.display()))?;
        write(&format!("lib/{pre}.rb"), PRELOAD)?;
        let old = std::env::var_os("RUBYLIB").unwrap_or_default();
        let paths = std::iter::once(lib).chain(std::env::split_paths(&old).filter(|p| !p.as_os_str().is_empty()));
        rubylib = Some(std::env::join_paths(paths).map_err(|e| format!("rbcop: RBCOP_FALLBACK: RUBYLIB: {e}"))?);
    }
    let rubyopt = match std::env::var("RUBYOPT") {
        Ok(v) if !v.is_empty() => format!("-r{pre} {v}"),
        _ => format!("-r{pre}"),
    };
    let mut cmd = Command::new(resolve_program(bin));
    cmd.args(words);
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    cmd.current_dir(cwd)
        .env_remove("RBCOP_FALLBACK")
        // rbcop has applied `.rubocop` and RUBOCOP_OPTS and forwards what the child needs. Read
        // again, a `--format`, `-o` or `--stderr` there would break the output protocol.
        .env_remove("RUBOCOP_OPTS")
        .env("RUBYOPT", rubyopt)
        .env("RBCOP_FALLBACK_PRELOAD", format!("-r{pre}"))
        .env("RBCOP_REGISTRY", rbcop::helpers::cop_registry::REGISTRY.join(","))
        .env("RBCOP_NATIVE_GEMS", rbcop::plugin::plugins().map(|p| p.gem).collect::<Vec<_>>().join(","))
        .stdin(Stdio::null());
    // A registered plugin's gem need not have every cop its Rust has: RuboCop would refuse their
    // names in --except and in the config, which rbcop has checked.
    let registered = rbcop::plugin::registered_cops();
    if !registered.is_empty() {
        args.push("--ignore-unrecognized-cops".into());
        cmd.env("RBCOP_REGISTERED", registered.iter().map(|c| c.name).collect::<Vec<_>>().join(","));
    }
    if let Some(paths) = rubylib {
        cmd.env("RUBYLIB", paths);
    }
    let o = c.opts;
    if let Some(cfg) = &o.config_file {
        args.extend(["--config".into(), cfg.into()]);
    }
    if !o.only.is_empty() {
        args.extend(["--only".into(), o.only.join(",").into()]);
    }
    // The pending flags are forwarded only as given: --disable-pending-cops wins over `NewCops:
    // enable` (Registry#enabled_pending_cop?). The child's pending-cops banner is silenced by the
    // formatter file; rbcop prints its own.
    for (on, flag) in [
        (o.enable_pending_cops, "--enable-pending-cops"),
        (o.disable_pending_cops, "--disable-pending-cops"),
        (o.force_default_config, "--force-default-config"),
        (rbcop::directives::ignoring_disable_comments(), "--ignore-disable-comments"),
        (rbcop::runner::display_suppressed(), "--display-suppressed"),
        (rbcop::helpers::lsp::enabled(), "--editor-mode"),
        (o.ignore_parent_exclusion, "--ignore-parent-exclusion"),
        (o.ignore_unrecognized_cops && registered.is_empty(), "--ignore-unrecognized-cops"),
        (o.safe, "--safe"),
        (o.all_cops == Some(true), "--enable-all-cops"),
        (o.all_cops == Some(false), "--disable-all-cops"),
        (o.preview == Some(true), "--preview"),
        (o.preview == Some(false), "--no-preview"),
        (c.only_guide, "--only-guide-cops"),
        (c.force_exclusion, "--force-exclusion"),
        (c.autocorrect == Some(Mode::Safe), "--autocorrect"),
        (c.autocorrect == Some(Mode::All), "--autocorrect-all"),
    ] {
        if on {
            args.push(flag.into());
        }
    }
    Ok(Setup { dir, formatter: fmt, cmd, args })
}

fn pass_args(cmd: &mut Command, args: &[std::ffi::OsString], dir: &Remove) -> Result<(), String> {
    // On Windows `rubocop` is a .bat, and cmd.exe runs at most 8,191 characters: --except alone is
    // longer. Elsewhere the files of a large project can pass ARG_MAX (1 MiB on macOS, the
    // environment included). The arguments go to a file then, which PRELOAD reads.
    if cfg!(windows) || args.iter().map(|a| a.len() + 1).sum::<usize>() > ARGV_BYTES {
        let bytes: Vec<_> = args.iter().map(|a| a.as_encoded_bytes()).collect();
        let path = dir.0.join("args");
        std::fs::write(&path, bytes.join(&0)).map_err(|e| format!("rbcop: RBCOP_FALLBACK: {}: {e}", path.display()))?;
        cmd.env("RBCOP_FALLBACK_ARGS", path);
    } else {
        cmd.args(args);
    }
    Ok(())
}

/// Reads the lines RbcopFallbackFormatter wrote into `found`.
fn parse_report(body: &str, program: &str, found: &mut Found) -> Result<(), String> {
    let mut names: HashMap<String, &'static str> = HashMap::new();
    // Under -a/-A, the sources the offenses were found in: one per correction round (#1007).
    let mut sources: Vec<Arc<str>> = Vec::new();
    for line in body.lines() {
        if let Some(hex) = line.strip_prefix("rbcop-fallback-source\t") {
            let bytes = unhex(hex).ok_or_else(|| format!("rbcop: RBCOP_FALLBACK: unexpected output from {program}"))?;
            let text = rbcop::source::lossless(bytes);
            sources.push(text.unwrap_or_else(|b| String::from_utf8_lossy(&b).into_owned()).into());
            continue;
        }
        if let Some(path) = line.strip_prefix("rbcop-fallback-uncached\t") {
            found.uncached.insert(PathBuf::from(unescape(path)));
            continue;
        }
        if line == "rbcop-fallback-errors" {
            ERRORED.store(true, Relaxed);
            continue;
        }
        // A cop rbcop implements whose class the required code replaced or patched: the child ran
        // it, so rbcop's port must not (#809).
        if let Some(cop) = line.strip_prefix("rbcop-fallback-custom\t") {
            let (cop, autocorrect) = cop.split_once('\t').unwrap_or((cop, "0"));
            if !rbcop::helpers::cop_registry::is_custom(cop) {
                rbcop::helpers::cop_registry::register_custom(vec![(cop.to_string(), autocorrect == "1")]);
            }
            continue;
        }
        let mut f: Vec<&str> = line.split('\t').collect();
        // The last two fields are optional (a stand-in child may print the eleven before them).
        if matches!(f.len(), 11 | 12) {
            f.resize(13, "");
        }
        let [
            path,
            start,
            end,
            severity,
            correctable,
            corrected,
            global,
            cop,
            message,
            disabled,
            justification,
            edits,
            source,
        ] = f[..]
        else {
            return Err(format!("rbcop: RBCOP_FALLBACK: unexpected output from {program}: {line}"));
        };
        let path = PathBuf::from(unescape(path));
        // Cop names live for the whole run.
        let cop: &'static str = names.entry(cop.to_string()).or_insert_with(|| Box::leak(cop.into()));
        let offense = Offense {
            start: start.parse().unwrap_or(0),
            end: end.parse().unwrap_or(0),
            cop,
            message: unescape(message),
            severity: Severity::parse(severity).unwrap_or(Severity::Convention),
            correctable: correctable == "1",
            global: global == "1",
            corrected: corrected == "1",
            source: source.parse().ok().and_then(|n: usize| sources.get(n).cloned()),
            disabled: disabled == "1",
            justification: (!justification.is_empty()).then(|| unescape(justification)),
            todo: false,
            edits: (!edits.is_empty()).then(|| edits.split(';').filter_map(parse_edit).collect()),
        };
        found.offenses.entry(path).or_default().push(offense);
    }
    Ok(())
}

/// One buffer for the server's RuboCop to inspect.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub path: &'a Path,
    pub source: &'a str,
    pub only: &'a [String],
    pub except: &'a [String],
    /// The cops rbcop runs itself; empty: RuboCop runs every cop (Store::copless_plugin_file).
    pub implemented: &'a [&'a str],
    pub autocorrect: Option<Mode>,
    /// CallOptions::editing
    pub editing: bool,
}

/// What it found there.
pub struct Reply {
    pub offenses: Vec<Offense>,
    /// Runner#errors and #warnings, which it has printed.
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// The corrections looped (Runner::InfiniteCorrectionLoop, among `errors`).
    pub looped: bool,
    /// The buffer, corrected under `autocorrect`.
    pub source: String,
}

/// Why there is no `Reply`: RuboCop ended, or it could not inspect this buffer.
pub enum Failure {
    Ended(String),
    Request(String),
}

/// A RuboCop that stays running for `--lsp` and `--mcp` (src/fallback_server.rb), so the project's
/// configuration and cops load once. It ends when its stdin closes, so also when rbcop is killed.
/// Its code and configuration are those of its start, as in RuboCop's own servers.
pub struct Server {
    program: String,
    child: std::process::Child,
    requests: std::process::ChildStdin,
    replies: std::io::BufReader<std::process::ChildStdout>,
    /// The next request rebuilds the project index.
    pub reset_index: bool,
    /// It has answered a request.
    pub answered: bool,
}

/// What a reply starts with (RbcopServer::MARK).
const REPLY: &[u8] = b"\x1Erbcop-fallback ";

impl Server {
    /// Starts RuboCop and waits until it has loaded its configuration.
    pub fn start(program: &str, opts: &Options, cwd: &Path) -> Result<Server, String> {
        // The command line's --only is for its own run: a server's cops come with each request.
        let opts = Options { only: Vec::new(), ..opts.clone() };
        let c = Child {
            program,
            what: "",
            opts: &opts,
            except: &[],
            only_guide: false,
            force_exclusion: false,
            autocorrect: None,
            stdin: None,
            parallel: false,
            roots: &[],
        };
        let Setup { dir, formatter, mut cmd, mut args } = setup(&c, cwd, &format!("{FORMATTER}\n{SERVER}"))?;
        args.extend(["--cache".into(), "false".into(), "--require".into(), formatter.into()]);
        pass_args(&mut cmd, &args, &dir)?;
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("rbcop: RBCOP_FALLBACK: cannot run {program}: {e}"))?;
        let requests = child.stdin.take().expect("piped");
        let replies = std::io::BufReader::new(child.stdout.take().expect("piped"));
        let mut server =
            Server { program: program.into(), child, requests, replies, reset_index: false, answered: false };
        server.reply()?;
        Ok(server)
    }

    /// `written`: files it must not load (Runtime::written).
    pub fn inspect(&mut self, r: &Request, written: &[PathBuf]) -> Result<Reply, Failure> {
        let list = |l: &mut dyn Iterator<Item = &str>| Json::Arr(l.map(|s| Json::Str(s.into())).collect());
        let mode = match r.autocorrect {
            None => Json::Null,
            Some(Mode::Safe) => Json::Str("safe".into()),
            Some(Mode::All) => Json::Str("all".into()),
        };
        let native = r.implemented.iter().copied().filter(|&n| n != "Lint/Syntax");
        let request = [
            ("path", Json::Str(rbcop::config::ruby_path(r.path))),
            ("source", Json::Str(r.source.into())),
            ("only", list(&mut r.only.iter().map(String::as_str))),
            ("except", list(&mut native.chain(r.except.iter().map(String::as_str)))),
            ("excluded", list(&mut r.except.iter().map(String::as_str))),
            ("autocorrect", mode),
            ("editing", Json::Bool(r.editing)),
            ("lsp", Json::Bool(rbcop::helpers::lsp::enabled())),
            ("every_cop", Json::Bool(r.implemented.is_empty())),
            ("written", Json::Arr(written.iter().map(|p| Json::Str(rbcop::config::ruby_path(p))).collect())),
            ("reset_index", Json::Bool(std::mem::take(&mut self.reset_index))),
        ];
        let line = Json::Obj(request.map(|(k, v)| (k.to_string(), v)).into()).text() + "\n";
        // A child that has ended: `reply` says so.
        let _ = std::io::Write::write_all(&mut self.requests, line.as_bytes());
        let reply = self.reply().map_err(Failure::Ended)?;
        self.answered = true;
        let failed = |why: &str| {
            Failure::Request(format!("rbcop: RBCOP_FALLBACK: {} failed on {}: {why}", self.program, r.path.display()))
        };
        if let Some(e) = reply.get("failed") {
            return Err(failed(&e.string()));
        }
        let report = reply.get("report").map_or(String::new(), Json::string);
        let body = report.strip_suffix("rbcop-fallback-done\n").ok_or_else(|| failed("it did not finish"))?;
        let mut found = Found::default();
        parse_report(body, &self.program, &mut found).map_err(Failure::Request)?;
        let strings = |key| reply.get(key).map_or(&[][..], Json::items).iter().map(Json::string).collect();
        Ok(Reply {
            offenses: found.offenses.into_values().flatten().collect(),
            errors: strings("errors"),
            warnings: strings("warnings"),
            looped: matches!(reply.get("looped"), Some(Json::Bool(true))),
            source: reply.get("source").map_or(String::new(), Json::string),
        })
    }

    /// The next reply. What a wrapper printed before RuboCop took over stdout goes to stderr.
    fn reply(&mut self) -> Result<Json, String> {
        use std::io::{BufRead, Write};
        loop {
            let mut line = Vec::new();
            if !matches!(self.replies.read_until(b'\n', &mut line), Ok(1..)) {
                let _ = self.child.kill();
                let status = self.child.wait().map_or(String::new(), |s| format!(" ({s})"));
                return Err(format!("rbcop: RBCOP_FALLBACK: {} ended{status}", self.program));
            }
            let at = line.windows(REPLY.len()).position(|w| w == REPLY);
            let _ = std::io::stderr().write_all(&line[..at.unwrap_or(line.len())]);
            if let Some(at) = at {
                return Json::parse(&String::from_utf8_lossy(&line[at + REPLY.len()..]))
                    .map_err(|e| format!("rbcop: RBCOP_FALLBACK: unexpected output from {}: {e}", self.program));
            }
        }
    }
}

/// Stopped rather than left to notice its closed stdin: a server drops the one it replaces.
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One `begin,end,hex(replacement)` correction of the formatter's `corrections` field.
pub fn parse_edit(s: &str) -> Option<(usize, usize, String)> {
    let mut f = s.split(',');
    let (b, e, bytes) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?, unhex(f.next()?)?);
    Some((b, e, String::from_utf8_lossy(&bytes).into_owned()))
}

/// The bytes Ruby's `unpack1('H*')` wrote.
fn unhex(hex: &str) -> Option<Vec<u8>> {
    let byte = |c: &[u8]| std::str::from_utf8(c).ok().and_then(|c| u8::from_str_radix(c, 16).ok());
    hex.as_bytes().chunks(2).map(byte).collect()
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_groups_by_department() {
        let cops: BTreeSet<String> = ["Rails/A", "Rails/B", "RSpec/C"].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            notice(&what(&cops, true, &[]), false),
            "rbcop: not running 3 cops it does not implement (RSpec: 1, Rails: 2) or cops from Ruby code the \
             config requires; set RBCOP_FALLBACK=1 to run them with RuboCop"
        );
        assert_eq!(
            notice(&what(&BTreeSet::new(), true, &[]), false),
            "rbcop: not running cops from Ruby code the config requires; set RBCOP_FALLBACK=1 to run them with RuboCop"
        );
        assert_eq!(
            notice(&what(&BTreeSet::new(), false, &["rubocop-erb"]), false),
            "rbcop: not running the Ruby code of plugin rubocop-erb; set RBCOP_FALLBACK=1 to run them with RuboCop"
        );
    }

    /// #1007: each offense keeps the source of the correction round that found it.
    #[test]
    fn offenses_refer_to_their_rounds_source() {
        let offense = |rest: &str| format!("a.rb\t0\t1\tconvention\t1\t1\t0\tA/B\tm\t0\t{rest}\n");
        let body = [
            "rbcop-fallback-source\t610a\n".to_string(),
            offense("\t\t0"),
            "rbcop-fallback-source\tc3a90a\n".into(),
            offense("\t0,1,62\t1"),
            offense("\t\t0"),
            // Without -a/-A, and from a stand-in child.
            offense("\t\t"),
            offense("\t"),
            offense(""),
        ];
        let mut found = Found::default();
        parse_report(&body.concat(), "rubocop", &mut found).unwrap();
        let sources: Vec<_> = found.offenses[Path::new("a.rb")].iter().map(|o| o.source.as_deref()).collect();
        assert_eq!(sources, [Some("a\n"), Some("é\n"), Some("a\n"), None, None, None]);
        assert!(parse_report("rbcop-fallback-source\tzz\n", "rubocop", &mut found).is_err());
    }

    /// #1001: a file the child leaves out has no key, so nothing is kept for it.
    #[test]
    fn checksums_are_part_of_the_key() {
        let checksums = parse_checksums("/p/a.rb\t\n/p/t\\tab.rb\tabc\n");
        let loaded = Loaded { digest: "d".into(), checksums };
        assert_eq!(loaded.key(Path::new("/p/a.rb")).as_deref(), Some("d|"));
        assert_eq!(loaded.key(Path::new("/p/t\tab.rb")).as_deref(), Some("d|abc"));
        assert_eq!(loaded.key(Path::new("/p/b.rb")), None);
    }

    #[test]
    fn unescape_reverses_the_formatter() {
        assert_eq!(unescape(r"a\tb\nc\\d"), "a\tb\nc\\d");
        assert_eq!(parse_edit("0,3,0a78"), Some((0, 3, "\nx".to_string())));
        assert_eq!(parse_edit("4,4,"), Some((4, 4, String::new())));
    }
}
