//! The library API, which lib.rs re-exports. Everything else is the command line's and may change
//! in any release.

use crate::config::{self, Options, Resolved, Store, validator};
use crate::cop::Offense;
use crate::helpers::cop_registry::{self, Loaded};
use crate::runner;
use std::path::Path;
use std::sync::Arc;

/// A resolved `.rubocop.yml`. Cheap to clone, and usable from any thread.
///
/// Configs are independent: the plugins and `require:`d files of one do not reach another. Cops
/// rbcop does not implement (a `require:`d file's) are skipped, with a [warning](Config::warnings).
#[derive(Clone)]
pub struct Config(Arc<Inner>);

#[derive(Clone)]
struct Inner {
    /// The one cop to run, whether or not `cfg` enables it (`--only`).
    only: Option<String>,
    /// Keep each offense's correction in `Offense::edits` ([`Config::record_edits`]).
    record_edits: bool,
    cfg: Arc<Resolved>,
    /// What loading this config registered: the registry its files are linted with.
    loaded: Arc<Loaded>,
    warnings: Vec<String>,
}

impl Config {
    /// `yaml` is the text of the config file at `path`, which need not exist. `inherit_from` is
    /// read from disk, relative to it. Only a file name that starts with `.rubocop` makes its
    /// directory the one `Include` and `Exclude` patterns are relative to; under any other name
    /// that is the working directory, as with `rubocop -c`.
    ///
    /// # Errors
    ///
    /// An invalid config, or one that needs Ruby (ERB, `inherit_gem`, a remote `inherit_from`, a
    /// plugin rbcop does not implement): the library never starts a process.
    pub fn from_yaml(yaml: &str, path: &Path) -> Result<Config, String> {
        Config::load(path, Some(yaml.into()), None)
    }

    /// [`Config::from_yaml`] with the file at `path`.
    ///
    /// # Errors
    ///
    /// Those of [`Config::from_yaml`], or the file cannot be read.
    pub fn from_file(path: &Path) -> Result<Config, String> {
        Config::load(path, None, None)
    }

    /// [`Config::from_yaml`], running `cop` alone.
    pub(crate) fn only(yaml: &str, path: &Path, cop: &str) -> Result<Config, String> {
        Config::load(path, Some(yaml.into()), Some(cop.into()))
    }

    /// Whether `cop` looks at `path` at all: its `Include` and `Exclude`, and the Ruby and Rails it is for.
    pub(crate) fn inspects(&self, cop: &str, path: &Path) -> bool {
        let cfg = &self.0.cfg;
        crate::plugin::cops().iter().find(|r| r.name == cop).is_some_and(|r| {
            let (min, max) = r.cop.ruby_range();
            (min..=max).contains(&cfg.target_ruby)
                && (r.cop.min_rails() == 0.0 || cfg.target_rails_version() >= r.cop.min_rails())
                && cfg.relevant(cfg.cop(cop), &config::expand_path(path, &config::cwd()))
        })
    }

    /// What RuboCop would print while loading this config.
    pub fn warnings(&self) -> &[String] {
        &self.0.warnings
    }

    /// This config, with every offense's correction kept in [`Offense::edits`] (byte ranges of
    /// the source text, as the JSON formatter prints them) when `on`. Without it `edits` is None.
    /// Only the calls made with the returned config record them.
    #[must_use]
    pub fn record_edits(&self, on: bool) -> Config {
        Config(Arc::new(Inner { record_edits: on, ..(*self.0).clone() }))
    }

    /// The least [`Mode`](crate::Mode) under which [`autocorrect`] corrects offenses of `cop` with
    /// this config: `Some(Mode::Safe)` when `-a` does, `Some(Mode::All)` when only `-A` does (a
    /// cop whose `Safe` or `SafeAutoCorrect` is false), None when no mode does (the cop has no
    /// correction, `AutoCorrect` turns it off, or rbcop does not implement it).
    pub fn autocorrect_mode(&self, cop: &str) -> Option<crate::Mode> {
        let registered = crate::plugin::cops().iter().find(|r| r.name == cop)?;
        if !registered.cop.correctable() {
            return None;
        }
        let settings = self.0.cfg.cop(cop);
        [crate::Mode::Safe, crate::Mode::All]
            .into_iter()
            .find(|&mode| crate::autocorrect::cop_autocorrects(settings, mode))
    }

    /// Whether `AllCops: Exclude` lists `path`. [`lint`] and [`autocorrect`] do not ask: a caller
    /// that finds files itself must.
    pub fn excludes(&self, path: &Path) -> bool {
        self.0.cfg.file_to_exclude(&config::expand_path(path, &config::cwd()))
    }

    fn load(path: &Path, text: Option<Arc<str>>, only: Option<String>) -> Result<Config, String> {
        crate::no_ruby::set();
        let path = config::expand_path(path, &config::cwd());
        let loaded = Arc::new(Loaded::new());
        let (cfg, warnings) = cop_registry::scoped(&loaded, || resolve(&path, text, only.as_deref()))
            .map_err(|e| e.strip_prefix("Error: ").unwrap_or(&e).to_string())?;
        Ok(Config(Arc::new(Inner { only, record_edits: false, cfg, loaded, warnings })))
    }

    /// The report, and under `mode` the corrected source: on a thread with the stack deep nesting
    /// needs, which the caller's may lack. What the runner keeps per thread starts out empty there.
    fn inspect(&self, source: &[u8], path: &Path, mode: Option<crate::Mode>) -> (Report, Option<String>) {
        let path = config::expand_path(path, &config::cwd());
        let inspected = std::thread::scope(|s| {
            let thread = std::thread::Builder::new().stack_size(runner::STACK_SIZE);
            let run = thread.spawn_scoped(s, || self.run(source, &path, mode)).map_err(|e| e.to_string())?;
            run.join().map_err(|_| "internal error".to_string())
        });
        inspected.unwrap_or_else(|e| {
            let errors = vec![format!("rbcop: not inspecting {}: {e}", config::ruby_path(&path))];
            let text = String::from_utf8_lossy(source).into_owned();
            (Report { offenses: Vec::new(), text, errors, warnings: Vec::new() }, None)
        })
    }

    fn run(&self, source: &[u8], path: &Path, mode: Option<crate::Mode>) -> (Report, Option<String>) {
        let cfg = &*self.0.cfg;
        let display = config::relative_path(path, &config::cwd());
        let selected = |cop: &str| match self.0.only.as_deref() {
            Some(only) => cop == only || cop == "Lint/Syntax",
            None => selected(cfg, cop),
        };
        let (file, corrected, looped) = crate::cop::with_recorded_edits(self.0.record_edits, || {
            cop_registry::scoped(&self.0.loaded, || match mode {
                None => (runner::inspect_bytes(path, &display, source.to_vec(), cfg, &selected), None, None),
                Some(mode) => {
                    let c =
                        crate::autocorrect::correct_bytes(path, &display, source.to_vec(), cfg, &selected, mode, true);
                    (c.report, c.source, c.error)
                }
            })
        });
        let (mut warnings, mut errors) = (Vec::new(), Vec::new());
        for (message, warning) in runner::take_file_errors() {
            if warning { warnings.push(message) } else { errors.push(message) }
        }
        warnings.extend(runner::take_file_warnings());
        warnings.extend(file.warnings);
        errors.extend(looped);
        errors.extend(file.abort);
        let mut offenses = file.offenses;
        if mode.is_none() {
            offenses.sort_by(|a, b| (a.start, a.cop, &a.message).cmp(&(b.start, b.cop, &b.message)));
        }
        (Report { offenses, text: file.text, errors, warnings }, corrected)
    }
}

/// Every cop runs but, with `AllCops: StyleGuideCopsOnly`, those without a style guide.
fn selected(cfg: &Resolved, cop: &str) -> bool {
    !cfg.all_cops().truthy("StyleGuideCopsOnly") || cfg.in_style_guide(cop)
}

/// The config at `path` and its warnings.
fn resolve(path: &Path, text: Option<Arc<str>>, only: Option<&str>) -> Result<(Arc<Resolved>, Vec<String>), String> {
    let opts = Options {
        config_file: Some(path.to_path_buf()),
        config_text: text,
        embedded: true,
        only: only.into_iter().map(String::from).collect(),
        ..Options::default()
    };
    let names = crate::plugin::cops().iter().map(|c| c.name).chain(["Lint/Syntax"]).collect();
    let mut store = Store::new(opts, names)?;
    // The command line goes on without the cops of a gem it may not look for.
    if let Some(refusal) = store.warnings.iter().find(|w| crate::no_ruby::refused(w)) {
        return Err(refusal.clone());
    }
    let cfg = store.for_dir(store.cwd().to_path_buf().as_path())?;
    validator::check_target_ruby(&cfg.hash, path, store.cwd())?;
    cfg.mobilize_team();
    validator::cop_validate_config(&cfg, |cop| selected(&cfg, cop) && cfg.cop_enabled(cop))?;
    let mut warnings: Vec<String> =
        store.emitted().chain(store.warnings.iter().map(String::as_str)).map(|w| w.trim_end().into()).collect();
    if store.requires_ruby_code() {
        warnings.push(format!("{}: cops in the Ruby files it requires are not run", config::ruby_path(path)));
    }
    Ok((cfg, warnings))
}

/// A cop rbcop implements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CopInfo {
    /// The qualified name, `Style/StringLiterals`.
    pub name: &'static str,
    /// Whether the cop can correct its offenses (`[Correctable]`), under some config.
    /// [`Config::autocorrect_mode`] says whether, and under which mode, with a given config.
    pub supports_autocorrect: bool,
}

/// Every cop rbcop implements, sorted by department then file name: the cops of RuboCop and of
/// the plugins rbcop has built in, then those of [`register`](crate::register)ed plugins.
pub fn cops() -> Vec<CopInfo> {
    crate::plugin::cops().iter().map(|r| CopInfo { name: r.name, supports_autocorrect: r.cop.correctable() }).collect()
}

/// What [`lint`] found in one file.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Report {
    /// In source order. Their byte offsets index [`Report::text`], or their own `source` where an
    /// autocorrected file's offense has one.
    pub offenses: Vec<Offense>,
    /// The source as cops see it: UTF-8, with CRLF line ends as LF. After [`autocorrect`], the
    /// corrected source. In a file whose magic comment says `ascii-8bit` or `binary`, each byte that
    /// is not UTF-8 is a private-use character, U+F700 plus the byte.
    pub text: String,
    /// Failures while inspecting this file: a cop that stopped, corrections that loop, a thread
    /// that did not start.
    pub errors: Vec<String>,
    /// What the command line prints as warnings for this file: a directive that names a
    /// cop without its department, a cop's own warning. They do not fail the run.
    pub warnings: Vec<String>,
}

/// What [`autocorrect`] did to one file.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Fixed {
    /// The new content, or None when nothing changed. To write it to a file use [`Fixed::bytes`]:
    /// like [`Report::text`], this has characters in place of bytes that are not UTF-8.
    pub source: Option<String>,
    /// Every offense found, the corrected ones included.
    pub report: Report,
}

impl Fixed {
    /// The new content as the command line writes it on Unix, or None when nothing changed. These
    /// are the bytes of `source`, except in a file whose magic comment says `ascii-8bit` or
    /// `binary`: there the bytes that are not UTF-8 are the ones the file had.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        self.source.as_deref().map(|s| crate::source::original(s).into_owned())
    }
}

/// Lints `source` as the content of `path`, which need not exist.
pub fn lint(source: &[u8], path: &Path, config: &Config) -> Report {
    config.inspect(source, path, None).0
}

/// Lints `source` as the content of `path` and corrects what it can. Writes no file.
pub fn autocorrect(source: &[u8], path: &Path, config: &Config, mode: crate::Mode) -> Fixed {
    let (report, source) = config.inspect(source, path, Some(mode));
    Fixed { source, report }
}
