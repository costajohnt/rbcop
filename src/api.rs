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

struct Inner {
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
        Config::load(path, Some(yaml.into()))
    }

    /// [`Config::from_yaml`] with the file at `path`.
    ///
    /// # Errors
    ///
    /// Those of [`Config::from_yaml`], or the file cannot be read.
    pub fn from_file(path: &Path) -> Result<Config, String> {
        Config::load(path, None)
    }

    /// What RuboCop would print while loading this config.
    pub fn warnings(&self) -> &[String] {
        &self.0.warnings
    }

    /// Whether `AllCops: Exclude` lists `path`. [`lint`] and [`autocorrect`] do not ask: a caller
    /// that finds files itself must.
    pub fn excludes(&self, path: &Path) -> bool {
        self.0.cfg.file_to_exclude(&config::expand_path(path, &config::cwd()))
    }

    fn load(path: &Path, text: Option<Arc<str>>) -> Result<Config, String> {
        crate::no_ruby::set();
        let path = config::expand_path(path, &config::cwd());
        let loaded = Arc::new(Loaded::new());
        let (cfg, warnings) = cop_registry::scoped(&loaded, || resolve(&path, text))
            .map_err(|e| e.strip_prefix("Error: ").unwrap_or(&e).to_string())?;
        Ok(Config(Arc::new(Inner { cfg, loaded, warnings })))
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
            (Report { offenses: Vec::new(), text: String::from_utf8_lossy(source).into_owned(), errors }, None)
        })
    }

    fn run(&self, source: &[u8], path: &Path, mode: Option<crate::Mode>) -> (Report, Option<String>) {
        let cfg = &*self.0.cfg;
        let display = config::relative_path(path, &config::cwd());
        let selected = |cop: &str| selected(cfg, cop);
        let (file, corrected, looped) = cop_registry::scoped(&self.0.loaded, || match mode {
            None => (runner::inspect_bytes(path, &display, source.to_vec(), cfg, &selected), None, None),
            Some(mode) => {
                let c = crate::autocorrect::correct_bytes(path, &display, source.to_vec(), cfg, &selected, mode);
                (c.report, c.source, c.error)
            }
        });
        let mut errors: Vec<String> =
            runner::take_file_errors().into_iter().filter(|(_, warning)| !warning).map(|(e, _)| e).collect();
        errors.extend(looped);
        errors.extend(file.abort);
        let mut offenses = file.offenses;
        if mode.is_none() {
            offenses.sort_by(|a, b| (a.start, a.cop, &a.message).cmp(&(b.start, b.cop, &b.message)));
        }
        (Report { offenses, text: file.text, errors }, corrected)
    }
}

/// Every cop runs but, with `AllCops: StyleGuideCopsOnly`, those without a style guide.
fn selected(cfg: &Resolved, cop: &str) -> bool {
    !cfg.all_cops().truthy("StyleGuideCopsOnly") || cfg.in_style_guide(cop)
}

/// The config at `path` and its warnings.
fn resolve(path: &Path, text: Option<Arc<str>>) -> Result<(Arc<Resolved>, Vec<String>), String> {
    let opts =
        Options { config_file: Some(path.to_path_buf()), config_text: text, embedded: true, ..Options::default() };
    let names = crate::cops::ALL.iter().map(|c| c.name).chain(["Lint/Syntax"]).collect();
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

/// What [`lint`] found in one file.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Report {
    /// In source order. Their byte offsets index [`Report::text`], or their own `source` where an
    /// autocorrected file's offense has one.
    pub offenses: Vec<Offense>,
    /// The source as cops see it: UTF-8, with CRLF line ends as LF. After [`autocorrect`], the
    /// corrected source.
    pub text: String,
    /// Failures while inspecting this file: a cop that stopped, corrections that loop, a thread
    /// that did not start.
    pub errors: Vec<String>,
}

/// What [`autocorrect`] did to one file.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Fixed {
    /// The new content, or None when nothing changed.
    pub source: Option<String>,
    /// Every offense found, the corrected ones included.
    pub report: Report,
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
