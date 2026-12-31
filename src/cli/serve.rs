//! What `--lsp` and `--mcp` share: RuboCop 1.93.0's LSP::Runtime (a buffer inspected or formatted
//! as a path, its offenses as LSP diagnostics or as they are), the URI helpers and the JSON both
//! protocols speak.

use super::{Badges, fallback};
use rbcop::autocorrect::Mode;
use rbcop::config::{Options, Resolved, Store, expand_path, relative_path};
use rbcop::formatter::{self, Annotate, Off, json};
use rbcop::runner::{self, FileReport};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// LSP::Runtime over its StdinRunner. The cops rbcop does not implement run in a RuboCop it keeps
/// (`fallback::Server`), only under RBCOP_FALLBACK=1: opening a project runs none of its code.
pub struct Runtime {
    pub store: Store,
    pub cwd: PathBuf,
    /// StdinRunner#config_for_working_directory: documentation URLs come from it.
    pwd_config: Arc<Resolved>,
    /// Runtime#config_only_options: `Lint` (lintMode) and `Layout` (layoutMode).
    pub only: Vec<String>,
    /// StdinRunner's @project_index_built: the index is built from disk at the first run and
    /// reused until `reset_project_index`.
    index_built: bool,
    /// Runtime#raise_cop_error: when off, cop errors and correction loops are kept in `errors`
    /// and the run goes on.
    pub raise_cop_error: bool,
    /// Runtime#errors and #warnings: the last run's, as printed.
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// The files a client had `--mcp` write: the RuboCop child does not load them as Ruby code.
    pub written: Vec<PathBuf>,
    /// The command line's, for the RuboCop child.
    opts: Options,
    rubocop: Fallback,
}

/// The RuboCop child of `Runtime`.
enum Fallback {
    /// Not needed yet.
    Idle,
    /// None to run (`fallback::rubocop`).
    Off,
    Running(Box<fallback::Server>),
    /// It did not start, or ended without an answer, for this reason: started again only after
    /// `reset_project_index`, not at every key.
    Failed(String),
}

/// What a caller adds for one call (Runtime#call_options): `only` and `except` select the cops
/// (an `only` replaces the lint/layout mode's departments), `editing` holds back the corrections
/// of `AutoCorrect: contextual` cops.
#[derive(Clone, Default)]
pub struct CallOptions {
    pub only: Vec<String>,
    pub except: Vec<String>,
    pub editing: bool,
}

/// Why a run failed: a RuboCop::Error (`Rubo`, its message) or anything else.
pub enum Fail {
    Rubo(String),
    Other(String),
}

impl From<Fail> for String {
    fn from(f: Fail) -> String {
        match f {
            Fail::Rubo(e) | Fail::Other(e) => e,
        }
    }
}

impl From<String> for Fail {
    fn from(e: String) -> Fail {
        Fail::Other(e)
    }
}

/// What a run returns: the report and, when autocorrecting, the corrected source.
pub struct Run {
    pub report: FileReport,
    pub corrected: Option<String>,
    /// LSP::DisableCommentEdits' multiline literal ranges; None without a tree.
    literals: Option<Vec<(usize, usize)>>,
    /// The file's config (its MessageAnnotator settings).
    pub cfg: Arc<Resolved>,
    /// The corrections looped (Runner::InfiniteCorrectionLoop, kept with `raise_cop_error` off).
    pub looped: bool,
}

impl Run {
    /// The offenses `keep` picks, as the formatters see them (messages annotated).
    pub fn offs(&self, keep: impl Fn(&rbcop::cop::Offense) -> bool) -> Vec<Off> {
        let list: Vec<rbcop::cop::Offense> = self.report.offenses.iter().filter(|o| keep(o)).cloned().collect();
        formatter::offenses(&self.report.text, &list, |o| {
            formatter::annotate(&self.cfg, o.cop, &o.message, Annotate::default())
        })
    }
}

impl Runtime {
    /// LSP::Runtime.new: serving, with LSP enabled unless `lsp_mode` is off (`--mcp`, whose
    /// offenses keep the command line's locations and messages).
    pub fn new(store: Store, pwd_config: Arc<Resolved>, opts: Options, lsp_mode: bool) -> Runtime {
        // However the server was started: no RuboCop unless RBCOP_FALLBACK=1.
        fallback::editor_context();
        rbcop::helpers::lsp::STDIN_RUNS.store(true, Ordering::Relaxed);
        if lsp_mode {
            rbcop::helpers::lsp::start_serving();
        }
        let cwd = store.cwd().to_path_buf();
        Runtime {
            store,
            cwd,
            pwd_config,
            only: Vec::new(),
            index_built: false,
            raise_cop_error: true,
            errors: Vec::new(),
            warnings: Vec::new(),
            written: Vec::new(),
            opts,
            rubocop: Fallback::Idle,
        }
    }

    /// Runtime#reset_project_index: a file changed on disk, so the next run rebuilds the index.
    pub fn reset_project_index(&mut self) {
        self.index_built = false;
        match &mut self.rubocop {
            Fallback::Running(server) => server.reset_index = true,
            Fallback::Failed(_) => self.rubocop = Fallback::Idle,
            Fallback::Idle | Fallback::Off => {}
        }
    }

    /// Starts the RuboCop child, if there is one to run and it has not been started. Never after a
    /// client had `--mcp` write a file: the project's configuration could load it as Ruby code.
    pub fn start_rubocop(&mut self) {
        if let Fallback::Idle = self.rubocop {
            self.rubocop = match fallback::rubocop() {
                None => Fallback::Off,
                Some(program) if !self.written.is_empty() => self.fallback_failed(format!(
                    "rbcop: RBCOP_FALLBACK: {program} ended and is not started again: it could load the code this \
                     server wrote for its client; restart the server to run it"
                )),
                Some(program) => match fallback::Server::start(&program, &self.opts, &self.cwd) {
                    Ok(server) => Fallback::Running(Box::new(server)),
                    Err(e) => self.fallback_failed(e),
                },
            };
        }
    }

    /// `text` inspected (or corrected) by the RuboCop child: what its cops find. None when there is
    /// no child to run or it failed. A failure ends no request: rbcop's own offenses still count. It
    /// is named on stderr or, with `raise_cop_error` off, in `errors`.
    fn foreign(&mut self, request: &fallback::Request) -> Option<fallback::Reply> {
        self.start_rubocop();
        match &mut self.rubocop {
            Fallback::Idle | Fallback::Off => None,
            Fallback::Failed(e) => {
                if !self.raise_cop_error {
                    self.errors.push(e.clone());
                }
                None
            }
            Fallback::Running(server) => match server.inspect(request, &self.written) {
                Ok(reply) => Some(reply),
                Err(fallback::Failure::Request(e)) => {
                    eprintln!("{e}");
                    if !self.raise_cop_error {
                        self.errors.push(e);
                    }
                    None
                }
                Err(fallback::Failure::Ended(e)) => {
                    let answered = server.answered;
                    self.rubocop = self.fallback_failed(e.clone());
                    // One that worked is started again for the next request (`--mcp` never resets the
                    // index), if `start_rubocop` still may.
                    if answered {
                        self.rubocop = Fallback::Idle;
                    }
                    if !self.raise_cop_error {
                        self.errors.push(e);
                    }
                    None
                }
            },
        }
    }

    fn fallback_failed(&self, e: String) -> Fallback {
        eprintln!("{e}");
        Fallback::Failed(e)
    }

    /// Runtime#offenses: `text` inspected as `path`, each offense an LSP diagnostic.
    pub fn offenses(&mut self, path: &str, text: String) -> Result<Vec<String>, String> {
        let run = self.run(path, text, None, &CallOptions::default())?;
        self.diagnostics(path, &run)
    }

    /// Runtime#raw_offenses: `text` inspected as `path`, the offenses as they are.
    pub fn raw_offenses(&mut self, path: &str, text: String, options: &CallOptions) -> Result<Run, Fail> {
        self.run(path, text, None, options)
    }

    /// Runtime#format: `text` autocorrected as `path` (safe corrections only when `safe`). The
    /// run's `corrected` is `text` itself when nothing changed; Runtime#uncorrected_offenses are
    /// its report's offenses that are not `corrected`, located in that source.
    pub fn format_run(&mut self, path: &str, text: String, safe: bool, options: &CallOptions) -> Result<Run, Fail> {
        let mut run = self.run(path, text.clone(), Some(if safe { Mode::Safe } else { Mode::All }), options)?;
        run.corrected.get_or_insert(text);
        Ok(run)
    }

    /// Runtime#format, as `--lsp` calls it.
    pub fn format(&mut self, path: &str, text: String, safe: bool) -> Result<String, String> {
        Ok(self.format_run(path, text, safe, &CallOptions::default())?.corrected.unwrap_or_default())
    }

    /// StdinRunner#run: the buffer inspected (or autocorrected) as `path`, with the
    /// `--force-exclusion` of `-s` and the cops Runtime#call_options selects. StdinRunner forgets
    /// the mobilized cops whenever that selection changes, so every run gets its own.
    fn run(&mut self, path: &str, text: String, mode: Option<Mode>, options: &CallOptions) -> Result<Run, Fail> {
        self.errors.clear();
        self.warnings.clear();
        let abs = expand_path(Path::new(path), &self.cwd);
        let skipped = |text: String| Run {
            report: FileReport { offenses: Vec::new(), text, warnings: Vec::new(), abort: None, diffs: Vec::new() },
            corrected: None,
            literals: None,
            cfg: self.pwd_config.clone(),
            looped: false,
        };
        let excluded = self.store.for_dir(&self.cwd)?.file_to_exclude(&abs);
        // Runner#run builds the index from the targets (none when excluded) before inspecting.
        if !self.index_built && self.pwd_config.all_cops().truthy("UseProjectIndex") {
            let targets = if excluded { Vec::new() } else { vec![abs.clone()] };
            super::build_project_index(&mut self.store, &self.pwd_config, &targets, true, false)?;
        }
        self.index_built = true;
        if excluded {
            return Ok(skipped(text));
        }
        let cfg = self.store.for_file(&abs)?;
        // Runtime#call_options: without an `only`, the lint/layout mode's departments.
        let mut only = if options.only.is_empty() { self.only.clone() } else { options.only.clone() };
        let mut except = options.except.clone();
        // Runner#mobilize_team: Runner#qualify_option_cop_names, then validate_cop_list.
        let (warnings, error) = super::qualify_cop_lists(Some(&mut only), &mut except);
        for w in warnings {
            eprintln!("{w}");
        }
        if let Some(e) = error {
            return Err(Fail::Rubo(e.strip_prefix("Error: ").unwrap_or(&e).to_string()));
        }
        let badges = Badges::new(&only, &except, false);
        cfg.mobilize_team();
        rbcop::config::validator::cop_validate_config(&cfg, |cop| {
            badges.badge_selected(cop, &cfg) && cfg.cop_enabled(cop)
        })?;
        rbcop::config::validator::check_parser_engine(&cfg, &self.cwd)?;
        let plugin_file = self.store.copless_plugin_file(&cfg, &abs);
        let guide_only = badges.guide_only(&cfg);
        let selected = |cop: &str| !plugin_file && badges.badge_selected_in(cop, &cfg, guide_only);
        let display = relative_path(&abs, &self.cwd);
        // As on the command line: RuboCop corrects first, and rbcop goes on from its result.
        let names = fallback::native();
        let unrunnable = plugin_file || self.store.requires_ruby_code() || {
            let implemented = names.iter().copied().collect();
            !fallback::unimplemented([&*cfg], &implemented, |cop, cfg| badges.badge_selected(cop, cfg)).is_empty()
        };
        let names = if plugin_file { Vec::new() } else { fallback::known(names, [&*cfg]) };
        let request = fallback::Request {
            path: &abs,
            source: "",
            only: &only,
            except: &except,
            implemented: &names,
            autocorrect: None,
            editing: options.editing,
        };
        let mut found = if unrunnable {
            self.foreign(&fallback::Request { source: &text, autocorrect: mode, ..request })
        } else {
            None
        };
        let corrected_first = match &mut found {
            Some(f) if mode.is_some() && f.source != text => Some(std::mem::take(&mut f.source)),
            _ => None,
        };
        let text = corrected_first.clone().unwrap_or(text);
        rbcop::config::value::reset_run_budget();
        runner::take_literal_ranges();
        rbcop::helpers::lsp::EDITING.store(options.editing, Ordering::Relaxed);
        let linted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match mode {
            None => (runner::inspect(&abs, &display, text, &cfg, &selected), None, None),
            Some(mode) => {
                let c = rbcop::autocorrect::correct_text(&abs, &display, text, &cfg, &selected, mode);
                (c.report, c.source, c.error)
            }
        }));
        rbcop::helpers::lsp::EDITING.store(false, Ordering::Relaxed);
        let literals = runner::take_literal_ranges();
        let warnings = runner::take_file_warnings();
        // The cop errors, with the directive warnings RuboCop prints among them (`true`): those
        // only go to stderr.
        let entries = runner::take_file_errors();
        for w in warnings.iter().chain(entries.iter().map(|e| &e.0)) {
            eprintln!("{w}");
        }
        let errors: Vec<String> = entries.into_iter().filter(|e| !e.1).map(|e| e.0).collect();
        let errored = runner::take_errored();
        // Runner#errors has no summary here; drained so a long session's thread stays bounded.
        let _ = runner::take_errors();
        rbcop::autogen::take_file();
        let (mut report, corrected, loop_error) =
            linted.map_err(|_| format!("rbcop: internal error while inspecting {}", rbcop::config::ruby_path(&abs)))?;
        for w in &report.warnings {
            eprintln!("{w}");
        }
        // StdinRunner raises cop errors (`raise_cop_error: true`) and infinite loops: no response.
        if self.raise_cop_error {
            if let Some(e) = loop_error {
                return Err(Fail::Other(format!("RuboCop::Runner::InfiniteCorrectionLoop {e}")));
            }
            if errored || found.as_ref().is_some_and(|f| !f.errors.is_empty()) {
                return Err(Fail::Other(format!("RuboCop::ErrorWithAnalyzedFileLocation inspecting {display}")));
            }
        }
        // Runner#run: with cop errors kept, the error that then ends the run (an ambiguous cop
        // name in a directive).
        if let Some(e) = &report.abort {
            return Err(Fail::Rubo(e.strip_prefix("Error: ").unwrap_or(e).to_string()));
        }
        let looped = loop_error.is_some() || found.as_ref().is_some_and(|f| f.looped);
        let corrected = corrected.or(corrected_first);
        // What is left after correcting is located in the final source; `--lsp` only wants that.
        if mode.is_some() && found.is_some() {
            // A loop ends RuboCop's run, with what it had found by then.
            found = match found {
                _ if self.raise_cop_error => None,
                Some(f) if f.looped => Some(f),
                _ => self.foreign(&fallback::Request { source: &report.text, ..request }),
            };
        }
        self.errors.extend(errors.into_iter().chain(loop_error));
        self.warnings = warnings;
        if let Some(f) = found {
            report.offenses.extend(f.offenses);
            self.errors.extend(f.errors);
            self.warnings.extend(f.warnings);
        }
        Ok(Run { report, corrected, literals, cfg, looped })
    }

    /// Runtime#offenses: each offense as LSP::Diagnostic#to_lsp_diagnostic writes it.
    fn diagnostics(&self, path: &str, run: &Run) -> Result<Vec<String>, String> {
        let text = &run.report.text;
        let offenses = formatter::offenses(text, &run.report.offenses, |o| {
            formatter::annotate(&run.cfg, o.cop, &o.message, Annotate::default())
        });
        if offenses.is_empty() {
            return Ok(Vec::new());
        }
        let uri = ensure_uri_scheme(path)?;
        let starts = formatter::line_starts(text);
        let line_of = |off: usize| starts.partition_point(|&s| s <= off.min(text.len()));
        let line_text = |line: usize| {
            let s = starts[line - 1];
            text[s..].split('\n').next().unwrap_or("")
        };
        let position = |line: usize, character: usize| format!("{{\"line\":{line},\"character\":{character}}}");
        let edit = |start: String, end: String, new: &str| {
            format!("{{\"range\":{{\"start\":{start},\"end\":{end}}},\"newText\":{}}}", json(new))
        };
        let document_edit = |edits: Vec<String>| {
            format!(
                "{{\"documentChanges\":[{{\"textDocument\":{{\"version\":null,\"uri\":{}}},\"edits\":[{}]}}]}}",
                json(&uri),
                edits.join(",")
            )
        };
        let mut out = Vec::new();
        for o in &offenses {
            let line = &o.source_line;
            let correctable = o.edits.is_some();
            let mut actions = Vec::new();
            if let Some(edits) = &o.edits {
                // Diagnostic#offense_replacements: characters counted on the offense's own line.
                let at = |off: usize| {
                    let (l, c) = formatter::line_col_at(text, &starts, off);
                    position(l - 1, utf16(line, c - 1))
                };
                let edits = edits.iter().map(|(s, e, new)| edit(at(*s), at(*e), new)).collect();
                actions.push(format!(
                    "{{\"title\":{},\"kind\":\"quickfix\",\"isPreferred\":true,\"edit\":{}}}",
                    json(&format!("Autocorrect {}", o.cop)),
                    document_edit(edits)
                ));
            }
            let literal = run
                .literals
                .as_ref()
                .and_then(|ranges| ranges.iter().find(|&&(s, e)| o.line >= line_of(s) && o.line < line_of(e.max(s))));
            let disable = match literal {
                // DisableCommentEdits#block_disable_comments: around the literal's whole lines.
                Some(&(s, e)) => {
                    let (first, last) = (line_of(s), line_of(e.max(s)));
                    let indent: &str = {
                        let t = line_text(first);
                        &t[..t.len() - t.trim_start_matches([' ', '\t', '\r', '\n', '\x0c', '\x0b']).len()]
                    };
                    vec![
                        edit(
                            position(first - 1, 0),
                            position(first - 1, 0),
                            &format!("{indent}# rubocop:disable {}\n", o.cop),
                        ),
                        edit(
                            position(last - 1, utf16(line_text(last), usize::MAX)),
                            position(last - 1, utf16(line_text(last), usize::MAX)),
                            &format!("\n{indent}# rubocop:enable {}", o.cop),
                        ),
                    ]
                }
                None => {
                    let eol = position(o.line - 1, utf16(line, usize::MAX));
                    let comment = if line.contains(" # rubocop:disable ") {
                        format!(",{}", o.cop)
                    } else {
                        format!(" # rubocop:disable {}", o.cop)
                    };
                    vec![edit(eol.clone(), eol, &comment)]
                }
            };
            actions.push(format!(
                "{{\"title\":{},\"kind\":\"quickfix\",\"edit\":{}}}",
                json(&format!("Disable {} for this line", o.cop)),
                document_edit(disable)
            ));
            out.push(diagnostic(o, correctable, formatter::docs_url(&self.pwd_config, o.cop), &actions));
        }
        Ok(out)
    }
}

/// LSP::Diagnostic#to_lsp_diagnostic, in LanguageServer::Protocol::Interface::Diagnostic's key order.
fn diagnostic(o: &Off, correctable: bool, docs: Option<String>, actions: &[String]) -> String {
    let (begin, end) = o.highlight();
    let line = o.line - 1;
    let severity = match o.severity.name() {
        "fatal" | "error" => 1,
        "warning" => 2,
        "convention" => 3,
        _ => 4,
    };
    let mut message = o.message.clone();
    if !correctable {
        message.push_str("\n\nThis offense is not autocorrectable.\n");
    }
    let docs = docs.map_or(String::new(), |href| format!(",\"codeDescription\":{{\"href\":{}}}", json(&href)));
    format!(
        "{{\"range\":{{\"start\":{{\"line\":{line},\"character\":{}}},\"end\":{{\"line\":{line},\"character\":{}}}}},\
         \"severity\":{severity},\"code\":{}{docs},\"source\":\"RuboCop\",\"message\":{},\
         \"data\":{{\"correctable\":{correctable},\"code_actions\":[{}]}}}}",
        utf16(&o.source_line, begin),
        utf16(&o.source_line, end),
        json(o.cop),
        json(&message),
        actions.join(",")
    )
}

/// Diagnostic#to_position_character: the UTF-16 length of the first `chars` characters of `line`.
fn utf16(line: &str, chars: usize) -> usize {
    line.chars().take(chars).map(char::len_utf16).sum()
}

/// Routes#convert_file_uri_to_path: `URI.decode_www_form_component(uri.delete_prefix('file://'))`.
pub fn uri_path(uri: &str) -> Result<String, String> {
    let s = uri.strip_prefix("file://").unwrap_or(uri);
    // file:///C:/a.rb names C:/a.rb on Windows.
    #[cfg(windows)]
    let s = s.strip_prefix('/').filter(|r| r.as_bytes().get(1) == Some(&b':')).unwrap_or(s);
    let s = s.as_bytes();
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'+' => out.push(b' '),
            b'%' => {
                let byte = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
                out.push(byte.ok_or_else(|| format!("ArgumentError invalid %-encoding ({uri})"))?);
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Diagnostic#ensure_uri_scheme: `URI.parse(path)`, scheme `file` when it has none.
fn ensure_uri_scheme(path: &str) -> Result<String, String> {
    // URI::RFC3986_Parser: anything outside these characters (a space, non-ASCII) or a stray `%`
    // is an InvalidURIError.
    let b = path.as_bytes();
    let valid = b.iter().enumerate().all(|(i, &c)| {
        c.is_ascii_alphanumeric()
            || b"-._~!$&'()*+,;=:@/?#".contains(&c)
            || (c == b'%' && b.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)))
    }) && path.matches('#').count() <= 1;
    if !valid {
        return Err(format!("URI::InvalidURIError bad URI (is not URI?): {path:?}"));
    }
    let scheme = path.split_once(':').is_some_and(|(s, _)| {
        s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    // Windows: `C:/a.rb` is a drive, not a `C` scheme (uri_path took it from `file:///C:/a.rb`).
    let drive =
        cfg!(windows) && path.as_bytes().get(1) == Some(&b':') && path.starts_with(|c: char| c.is_ascii_alphabetic());
    Ok(if drive {
        format!("file:///{path}")
    } else if scheme {
        path.to_string()
    } else {
        format!("file://{path}")
    })
}

/// A parsed JSON value (`JSON.parse(message, symbolize_names: true)`), keys in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// The literal as written.
    // ponytail: echoed as written; Ruby would print a float as `Float#to_s` (`1e2` as `100.0`).
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn dig(&self, keys: &[&str]) -> Option<&Json> {
        keys.iter().try_fold(self, |j, k| j.get(k))
    }

    pub fn items(&self) -> &[Json] {
        match self {
            Json::Arr(a) => a,
            _ => &[],
        }
    }

    pub fn int(&self) -> Option<i64> {
        match self {
            Json::Num(n) => n.parse().ok(),
            _ => None,
        }
    }

    /// A string's value; any other value as `to_s` would print it.
    pub fn string(&self) -> String {
        match self {
            Json::Str(s) => s.clone(),
            Json::Null => String::new(),
            other => other.text(),
        }
    }

    /// JSON.generate
    pub fn text(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(b) => b.to_string(),
            Json::Num(n) => n.clone(),
            Json::Str(s) => json(s),
            Json::Arr(a) => format!("[{}]", a.iter().map(Json::text).collect::<Vec<_>>().join(",")),
            Json::Obj(m) => format!(
                "{{{}}}",
                m.iter().map(|(k, v)| format!("{}:{}", json(k), v.text())).collect::<Vec<_>>().join(",")
            ),
        }
    }

    pub fn parse(s: &str) -> Result<Json, String> {
        let mut p = Parser { s: s.as_bytes(), i: 0, depth: 0 };
        let v = p.value()?;
        p.ws();
        if p.i != p.s.len() {
            return Err(format!("unexpected character at {}", p.i));
        }
        Ok(v)
    }
}

/// Ruby's JSON.parse default `max_nesting`: deeper input is a parse error, not a stack overflow.
const MAX_NESTING: usize = 100;

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    /// Arrays and objects open around the current position.
    depth: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    /// The four hex digits of a `\u` escape.
    fn hex4(&mut self) -> Result<u32, String> {
        let h = self.s.get(self.i..self.i + 4).ok_or_else(|| format!("incomplete unicode escape at {}", self.i))?;
        // from_str_radix alone would take a sign (`\u+041`).
        if !h.iter().all(u8::is_ascii_hexdigit) {
            return Err(format!("invalid unicode escape at {}", self.i));
        }
        self.i += 4;
        u32::from_str_radix(std::str::from_utf8(h).map_err(|e| e.to_string())?, 16).map_err(|e| e.to_string())
    }

    fn eat(&mut self, lit: &str) -> bool {
        let ok = self.s[self.i..].starts_with(lit.as_bytes());
        if ok {
            self.i += lit.len();
        }
        ok
    }

    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        if matches!(self.s.get(self.i), Some(b'{' | b'[')) {
            if self.depth == MAX_NESTING {
                return Err(format!("nesting of {} is too deep", MAX_NESTING + 1));
            }
            self.depth += 1;
            let v = self.scalar_or_nested();
            self.depth -= 1;
            return v;
        }
        self.scalar_or_nested()
    }

    /// The digits at the current position (at least one), or None.
    fn digits(&mut self) -> Option<()> {
        let start = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        (self.i > start).then_some(())
    }

    /// RFC 8259 `number`: `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`.
    fn number(&mut self) -> Option<()> {
        self.eat("-");
        if !self.eat("0") {
            if !self.s.get(self.i).is_some_and(|c| (b'1'..=b'9').contains(c)) {
                return None;
            }
            self.digits()?;
        }
        if self.eat(".") {
            self.digits()?;
        }
        if self.s.get(self.i).is_some_and(|c| matches!(c, b'e' | b'E')) {
            self.i += 1;
            if !self.eat("+") {
                self.eat("-");
            }
            self.digits()?;
        }
        // `01`, `1-2`: a number directly followed by more number characters.
        if self.s.get(self.i).is_some_and(|c| matches!(c, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')) {
            return None;
        }
        Some(())
    }

    fn scalar_or_nested(&mut self) -> Result<Json, String> {
        let err = |i: usize| format!("unexpected token at {i}");
        match self.s.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut m: Vec<(String, Json)> = Vec::new();
                self.ws();
                if self.eat("}") {
                    return Ok(Json::Obj(m));
                }
                loop {
                    self.ws();
                    let Json::Str(k) = self.value()? else { return Err(err(self.i)) };
                    self.ws();
                    if !self.eat(":") {
                        return Err(err(self.i));
                    }
                    let v = self.value()?;
                    // Ruby's Hash: a repeated key keeps its place and takes the last value.
                    match m.iter_mut().find(|(key, _)| *key == k) {
                        Some(e) => e.1 = v,
                        None => m.push((k, v)),
                    }
                    self.ws();
                    if self.eat("}") {
                        return Ok(Json::Obj(m));
                    }
                    if !self.eat(",") {
                        return Err(err(self.i));
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.eat("]") {
                    return Ok(Json::Arr(a));
                }
                loop {
                    a.push(self.value()?);
                    self.ws();
                    if self.eat("]") {
                        return Ok(Json::Arr(a));
                    }
                    if !self.eat(",") {
                        return Err(err(self.i));
                    }
                }
            }
            Some(b'"') => {
                self.i += 1;
                let mut out = String::new();
                loop {
                    let start = self.i;
                    while self.s.get(self.i).is_some_and(|&c| c != b'"' && c != b'\\') {
                        self.i += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.s[start..self.i]).map_err(|e| e.to_string())?);
                    match self.s.get(self.i) {
                        Some(b'"') => {
                            self.i += 1;
                            return Ok(Json::Str(out));
                        }
                        Some(b'\\') => {
                            let c = *self.s.get(self.i + 1).ok_or_else(|| err(self.i))?;
                            self.i += 2;
                            match c {
                                b'"' | b'\\' | b'/' => out.push(c as char),
                                b'b' => out.push('\x08'),
                                b'f' => out.push('\x0c'),
                                b'n' => out.push('\n'),
                                b'r' => out.push('\r'),
                                b't' => out.push('\t'),
                                b'u' => {
                                    let hi = self.hex4()?;
                                    let code = if (0xD800..0xDC00).contains(&hi) && self.s[self.i..].starts_with(b"\\u")
                                    {
                                        self.i += 2;
                                        let lo = self.hex4()?;
                                        0x10000 + ((hi - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF)
                                    } else {
                                        hi
                                    };
                                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                                }
                                _ => return Err(err(self.i)),
                            }
                        }
                        _ => return Err(err(self.i)),
                    }
                }
            }
            Some(b'-' | b'0'..=b'9') => {
                let start = self.i;
                self.number().ok_or_else(|| err(start))?;
                Ok(Json::Num(String::from_utf8_lossy(&self.s[start..self.i]).into_owned()))
            }
            _ if self.eat("true") => Ok(Json::Bool(true)),
            _ if self.eat("false") => Ok(Json::Bool(false)),
            _ if self.eat("null") => Ok(Json::Null),
            _ => Err(err(self.i)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips_in_order() {
        let s = r#"{"b":[1,-2.5e3,true,null],"a":{"x":"ü😀\n\"/"},"b":0}"#;
        let j = Json::parse(s).unwrap();
        assert_eq!(j.text(), "{\"b\":0,\"a\":{\"x\":\"ü😀\\n\\\"/\"}}");
        assert!(Json::parse("{bad}").is_err());
    }

    /// Ruby's JSON.parse: max_nesting 100, RFC 8259 numbers, four hex digits per `\u`.
    #[test]
    fn json_rejects_what_ruby_rejects() {
        let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(Json::parse(&nested(100)).is_ok());
        assert!(Json::parse(&nested(101)).is_err());
        // Far past the old stack overflow: an error, not an abort.
        assert!(Json::parse(&"[".repeat(1_000_000)).is_err());
        assert!(Json::parse(&format!("{}1{}", r#"{"a":"#.repeat(101), "}".repeat(101))).is_err());
        for bad in ["[01]", "[1-2]", "[-]", "[1.]", "[1e]", "[.5]", "[+1]", r#"["\u+041"]"#] {
            assert!(Json::parse(bad).is_err(), "{bad}");
        }
        for good in ["[0]", "[-0.5e+3]", "[1E-2]", "[10]", r#"["é"]"#] {
            assert!(Json::parse(good).is_ok(), "{good}");
        }
    }

    #[test]
    fn uris() {
        assert_eq!(uri_path("file:///a%20b+c.rb").unwrap(), "/a b c.rb");
        assert_eq!(ensure_uri_scheme("/a/b.rb").unwrap(), "file:///a/b.rb");
        assert_eq!(ensure_uri_scheme("untitled:Untitled-1").unwrap(), "untitled:Untitled-1");
        assert!(ensure_uri_scheme("/a b.rb").is_err());
        assert_eq!(utf16("a😀b", 2), 3);
    }
}
