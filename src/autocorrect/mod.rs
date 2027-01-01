//! Autocorrect (`-a` / `-A`): RuboCop's Team corrector collation (lib/rubocop/cop/team.rb) and the
//! Runner's inspect-correct-reinspect loop (lib/rubocop/runner.rb, `do_inspection_loop`).

pub mod corrector;
pub mod tree_rewriter;

use crate::config::value::Value;
use crate::config::{CopConfig, Resolved};
use crate::cop::Offense;
use crate::formatter::{line_col_at, line_starts};
use crate::runner::{self, FileReport};
use corrector::Corrector;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `-a`: only cops whose `Safe` and `SafeAutoCorrect` are true.
    Safe,
    /// `-A`: every cop.
    All,
}

/// RuboCop's registry order, Cop.support_autocorrect? and `autocorrect_incompatible_with`, from
/// scripts/autocorrect_registry.rb.
struct Registry {
    order: HashMap<&'static str, usize>,
    supports_autocorrect: HashSet<&'static str>,
    incompatible: HashMap<&'static str, Vec<&'static str>>,
}

static REGISTRY: LazyLock<Registry> = LazyLock::new(|| {
    let mut r = Registry { order: HashMap::new(), supports_autocorrect: HashSet::new(), incompatible: HashMap::new() };
    for (i, line) in include_str!("registry.tsv").lines().enumerate() {
        let mut fields = line.split('\t');
        let name = fields.next().unwrap();
        r.order.insert(name, i);
        if fields.next() == Some("1") {
            r.supports_autocorrect.insert(name);
        }
        r.incompatible.insert(name, fields.collect());
    }
    r
});

/// Cop.support_autocorrect? in RuboCop for its own cops and the native plugins' (registry.tsv).
pub fn registry_supports_autocorrect(name: &str) -> bool {
    REGISTRY.supports_autocorrect.contains(name)
}

/// Every cop in registry.tsv, in its order.
pub fn registry_cops() -> impl Iterator<Item = &'static str> {
    include_str!("registry.tsv").lines().map(|l| l.split('\t').next().unwrap())
}

/// A cop's line in registry.tsv (RuboCop's registration order, plugins after RuboCop's own cops).
pub fn registry_position(name: &str) -> Option<usize> {
    REGISTRY.order.get(name).copied()
}

/// A cop's position in RuboCop's registry (load) order: RuboCop's own cops, then each native
/// plugin's in the order the plugins were loaded (registry.tsv keeps the order within one plugin);
/// unknown names sort last.
pub fn registry_index(name: &str) -> (usize, usize) {
    let plugin = crate::helpers::cop_registry::plugin_of(name).map_or(0, |p| {
        crate::helpers::cop_registry::loaded_plugins().iter().position(|l| l.gem == p.gem).map_or(usize::MAX, |i| i + 1)
    });
    (plugin, REGISTRY.order.get(name).copied().unwrap_or(usize::MAX))
}

static DISABLE_UNCORRECTABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `--disable-uncorrectable`
pub fn set_disable_uncorrectable() {
    DISABLE_UNCORRECTABLE.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn disable_uncorrectable() -> bool {
    DISABLE_UNCORRECTABLE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Cop::Base#autocorrect? (`correctable` is Cop.support_autocorrect?; `--disable-uncorrectable`
/// makes every cop correctable).
pub fn autocorrect(correctable: bool, cfg: &CopConfig, mode: Option<Mode>) -> bool {
    mode.is_some_and(|m| (correctable || disable_uncorrectable()) && cop_autocorrects(cfg, m))
}

/// AutocorrectLogic#skipped_unsafe_correction_with_disable_uncorrectable?
fn skipped_unsafe(cfg: &CopConfig, mode: Option<Mode>) -> bool {
    disable_uncorrectable()
        && mode == Some(Mode::Safe)
        && !(cfg.bool("Safe").unwrap_or(true) && cfg.bool("SafeAutoCorrect").unwrap_or(true))
}

/// Team#partition_by_correcting: the cop runs in the correcting pass (it autocorrects, or puts
/// todo comments where its unsafe correction is skipped).
pub fn correcting(correctable: bool, cfg: &CopConfig, mode: Option<Mode>) -> bool {
    autocorrect(correctable, cfg, mode) || skipped_unsafe(cfg, mode)
}

/// Whether the cop's uncorrected offenses get todo comments (`--disable-uncorrectable`).
pub fn todo(correctable: bool, cfg: &CopConfig, mode: Option<Mode>) -> bool {
    disable_uncorrectable() && correcting(correctable, cfg, mode)
}

/// AutocorrectLogic#disable_offense: `# rubocop:todo <cop>` at the end of the offense's first line,
/// or around its lines (`# rubocop:todo` before, `# rubocop:enable` after) when the comment would
/// make the line too long or land inside a multi-line literal.
pub fn disable_offense(
    c: &mut Corrector,
    src: &crate::source::Source,
    literals: &[(usize, usize)],
    config: &Resolved,
    cop: &str,
    start: usize,
    end: usize,
) {
    let eol = format!(" # rubocop:todo {cop}");
    // max_line_length
    let max = config
        .cop_enabled("Layout/LineLength")
        .then(|| config.for_cop("Layout/LineLength").num("Max").map_or(120.0, |n| n.f64()));
    let line_text = |off: usize| src.lines.get(src.line_of(off) - 1).copied().unwrap_or("");
    // line_with_eol_comment_too_long?
    let too_long = max.is_some_and(|m| (line_text(start).chars().count() + eol.chars().count()) as f64 > m);
    let line = src.line_of(start);
    let unbreakable = (start != end)
        .then(|| {
            literals.iter().copied().find(|&(ls, le)| {
                start < le && ls < end && (too_long || (line >= src.line_of(ls) && line < src.line_of(le)))
            })
        })
        .flatten();
    // range_by_lines: from the start of the first line to the end of the last (no newline).
    let by_lines = |(s, e): (usize, usize)| {
        let first = src.line_start(src.line_of(s));
        let last = src.line_of(e);
        (first, src.line_start(last) + src.lines.get(last - 1).map_or(0, |l| l.len()))
    };
    let around = match unbreakable {
        Some(r) => Some(by_lines(r)),
        None if too_long => Some(by_lines((start, end))),
        None => None,
    };
    match around {
        Some((s, e)) => {
            // disable_offense_before_and_after
            let first = line_text(s);
            let ws: String = first.chars().take_while(|ch| matches!(ch, ' ' | '\t' | '\x0b' | '\x0c' | '\r')).collect();
            c.wrap(s, e + 1, &format!("{ws}# rubocop:todo {cop}\n"), &format!("{ws}# rubocop:enable {cop}\n"));
        }
        None => {
            let eol_at = src.line_start(line) + line_text(start).len();
            c.insert_after(eol_at, eol_at, &eol);
        }
    }
}

/// Cop::AutocorrectLogic#autocorrect? for a cop that supports autocorrection (`Cop::correctable`).
pub fn cop_autocorrects(cfg: &CopConfig, mode: Mode) -> bool {
    // autocorrect_enabled?
    if matches!(cfg.get("AutoCorrect"), Some(Value::Bool(false)))
        || cfg.str("AutoCorrect") == Some("disabled")
        || (cfg.str("AutoCorrect") == Some("contextual") && crate::helpers::lsp::holds_contextual())
    {
        return false;
    }
    mode == Mode::All || (cfg.bool("Safe").unwrap_or(true) && cfg.bool("SafeAutoCorrect").unwrap_or(true))
}

/// Team#collate_corrections: merge each cop's corrector in registry order, skipping a cop whose
/// corrections clobber what is already merged or that is incompatible with an earlier merged cop,
/// whichever of the two lists the other (Team#autocorrect_incompatible?).
pub fn collate(mut by_cop: Vec<(&'static str, Corrector)>, source: Arc<str>) -> Option<Corrector> {
    by_cop.sort_by_key(|(name, _)| registry_index(name));
    let mut merged = Corrector::new(source);
    let incompatible = |a: &str, b: &str| REGISTRY.incompatible.get(a).is_some_and(|l| l.contains(&b));
    let mut applied: Vec<&str> = Vec::new();
    for (name, c) in &by_cop {
        if c.is_empty() || applied.iter().any(|other| incompatible(name, other) || incompatible(other, name)) {
            continue;
        }
        let _ = merged.merge(c); // suppress_clobbering
        applied.push(name);
    }
    (!merged.is_empty()).then_some(merged)
}

/// RuboCop's Runner::MAX_ITERATIONS.
const MAX_ITERATIONS: usize = 200;

/// Deliberate difference (#851): the size past which a corrected source counts as an infinite loop.
/// A correction that repeats part of its own input doubles the file on each pass, so memory and time
/// run out long before MAX_ITERATIONS. Far above what real corrections add, even splitting and
/// indenting a minified file.
fn growth_limit(original: usize) -> usize {
    original.saturating_mul(100).saturating_add(1 << 20)
}

/// The result of autocorrecting one file.
pub struct Corrected {
    pub report: FileReport,
    /// The new file content, if any correction was made.
    pub source: Option<String>,
    /// `Infinite loop detected in <path> and caused by <cops>`, if the loop gave up, or that the
    /// corrections would leave a syntax error; the file is not to be written then.
    pub error: Option<String>,
    /// With a correction from `correct_file`: the bytes read, for `write_source` to check that the
    /// file still holds them.
    pub read: Option<Vec<u8>>,
}

/// What the next ProcessedSource makes of a corrected source: the text, or Lint/Syntax's message.
/// RuboCop keeps each corrected source as UTF-8 and parses it again, so Parser::Source::Buffer
/// transcodes it from the encoding a magic comment (still or newly) on its first line names once
/// more: mojibake for non-ASCII text, or a transcoding error.
/// `on_disk`: it is read back from the file, not kept in memory as --stdin and --lsp do.
fn reread(corrected: &Arc<str>, on_disk: bool) -> Result<Arc<str>, String> {
    let written = if on_disk { as_written(corrected) } else { (**corrected).into() };
    match crate::source::reencode(written.as_bytes().to_vec()) {
        crate::source::Reencoded::Text(text) => Ok(Arc::from(text)),
        crate::source::Reencoded::Error(_, message) => Err(message),
        crate::source::Reencoded::AsIs(_) => Ok(Arc::from(written)),
    }
}

/// Util.emulate_write_read_cycle: a corrected source as `write_source` leaves it on disk. Ruby
/// writes files in text mode, which on Windows ends each line with CRLF.
pub fn as_written(corrected: &str) -> std::borrow::Cow<'_, str> {
    if crate::config::native_crlf() {
        corrected.replace("\r\n", "\n").replace('\n', "\r\n").into()
    } else {
        corrected.into()
    }
}

/// Runner#do_inspection_loop: inspect and correct until nothing changes. The report holds the
/// offenses corrected in earlier iterations (each with the source it was found in) plus all
/// offenses of the last iteration, deduplicated and sorted like RuboCop's. `read` is the source as
/// given; `original` as parsed; `written` as read (another text when transcoded), None when not UTF-8.
#[allow(clippy::too_many_arguments)]
fn correct(
    path: &Path,
    display: &str,
    read: &[u8],
    original: Arc<str>,
    written: Option<Arc<str>>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Mode,
    on_disk: bool,
) -> Corrected {
    crate::directives::take_warnings();
    runner::take_abort();
    let mut pass = inspection_loop(path, display, written, Ok(original.clone()), cfg, selected, mode, on_disk);
    // Runner#finalize_corrections: each loop's result against the source it started from. Both sides
    // are bytes, the file's as read and as they would be written: a text cannot hold all of them.
    let diff = |written: &str| (Arc::from(read), Arc::from(&*crate::source::original(&as_written(written))));
    let mut diffs = Vec::new();
    if pass.changed {
        diffs.push(diff(pass.written.as_ref().unwrap()));
    }
    let mut changed = pass.changed;
    let mut offenses = std::mem::take(&mut pass.offenses);
    // Runner#add_redundant_disables (skipped when the loop raised): Lint/RedundantCopDisableDirective
    // judges the final source against every offense found and not corrected
    // (`offenses.reject(&:corrected?)`, RuboCop 1.92.2), and when it removed directives the
    // whole loop runs again, then the check, until a source comes back (RuboCop 1.93.0).
    // (Nor when the file ends the run: Runner#check_for_redundant_disables? raised; nor when the
    // final source could not be transcoded: it has no comments.)
    let mut seen_sources: HashSet<Arc<str>> = pass.view.iter().cloned().collect();
    while let Ok(view) = pass.view.clone()
        && pass.error.is_none()
        && !runner::aborting()
    {
        let mut lines = Lines::default();
        // `offenses_by_iteration.flatten.uniq` keeps the first of equal offenses (a todo offense
        // found again as disabled in the next iteration is the corrected one), then
        // `offenses.reject(&:corrected?)` (RuboCop 1.92.2).
        let mut seen = HashSet::new();
        let mut checked: Vec<runner::Span> = Vec::new();
        for o in offenses.iter().chain(&pass.disabled) {
            let (line, col) = lines.line_col(o, o.start);
            if seen.insert((line, col, o.cop, o.message.clone(), o.severity)) && !o.corrected {
                checked.push((o.cop, line, lines.line_col(o, o.end.max(o.start)).0));
            }
        }
        let normalised = normalise(&view);
        let (mut found, corrector) =
            runner::redundant_disables(path, display, &normalised, cfg, selected, mode, &checked);
        for o in &mut found {
            o.source = Some(normalised.clone());
        }
        offenses.extend(found);
        let mut again = false;
        if let Some(c) = corrector {
            // RuboCop 1.92.2: the loop reruns on the corrected source (kept in memory under
            // `--diff`) and finds what is left again, so only the corrected offenses are kept
            // from before (`offenses.select(&:corrected?) | new_offenses`); `--diff` shows one
            // diff, from the file as read to the source the last loop ended with.
            let rewritten: Arc<str> = Arc::from(c.rewrite());
            pass = inspection_loop(
                path,
                display,
                Some(rewritten.clone()),
                reread(&rewritten, on_disk),
                cfg,
                selected,
                mode,
                on_disk,
            );
            diffs = vec![diff(pass.written.get_or_insert(rewritten))];
            offenses.retain(|o| o.corrected);
            offenses.append(&mut pass.offenses);
            changed = true;
            again = match pass.error.take() {
                Some(e) => {
                    runner::file_error(e);
                    false
                }
                None => pass.view.as_ref().is_ok_and(|v| seen_sources.insert(v.clone())),
            };
        }
        if !again {
            // Runner#file_offenses rejects the disabled offenses unless --display-suppressed.
            if runner::display_suppressed() {
                offenses.append(&mut pass.disabled);
            }
            break;
        }
    }
    let written = pass.written.unwrap_or_else(|| original.clone());
    let report = FileReport {
        offenses: uniq_sorted(offenses),
        text: normalise(pass.view.as_ref().unwrap_or(&written)).to_string(),
        warnings: crate::directives::take_warnings(),
        abort: runner::take_abort(),
        diffs,
    };
    Corrected { source: changed.then(|| written.to_string()), report, error: pass.error, read: None }
}

/// parser's Source::Buffer#source: CRLF normalised to LF (what cops see and corrections apply to).
fn normalise(text: &Arc<str>) -> Arc<str> {
    if text.contains("\r\n") { Arc::from(text.replace("\r\n", "\n")) } else { text.clone() }
}

/// One inspection loop's result.
struct Pass {
    /// Unsorted, may repeat.
    offenses: Vec<Offense>,
    /// The final source as written (the one given when nothing was corrected).
    written: Option<Arc<str>>,
    /// The final source as parsed, or the message of its transcoding error.
    view: Result<Arc<str>, String>,
    changed: bool,
    /// The infinite-loop error, if any.
    error: Option<String>,
    /// The last iteration's comment-disabled offenses.
    disabled: Vec<Offense>,
}

/// Runner#do_inspection_loop. Each iteration parses the source as written so far (RuboCop
/// re-reads the file, transcoding it again: `reread`): its raw text (CRLF intact, e.g. for
/// Layout/EndOfLine) and the normalised text the corrections apply to, so a CRLF a correction
/// produced (`a\r` + inserted `\n`) disappears only if a later pass corrects. `written` is the
/// first source as written (None: bytes no corrected source equals), `view` as parsed.
#[allow(clippy::too_many_arguments)]
fn inspection_loop(
    path: &Path,
    display: &str,
    mut written: Option<Arc<str>>,
    mut view: Result<Arc<str>, String>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Mode,
    on_disk: bool,
) -> Pass {
    // check_for_infinite_loop compares checksums of the sources as written.
    let mut seen: Vec<Option<Arc<str>>> = Vec::new();
    let mut disabled = Vec::new();
    let mut by_iteration: Vec<Vec<Offense>> = Vec::new();
    let mut changed = false;
    let mut error = None;
    let first = (written.clone(), view.clone());
    let limit = growth_limit(view.as_ref().map_or(0, |v| v.len()));
    let mut first_found = (Vec::new(), Vec::new());
    let mut recoded = false;
    loop {
        // check_for_infinite_loop, then the iteration limit.
        if let Some(start) = seen.iter().position(|s| s.is_some() && *s == written) {
            error = Some(infinite_loop(path, &by_iteration[start..]));
            break;
        }
        seen.push(written.clone());
        if seen.len() > MAX_ITERATIONS {
            error = Some(infinite_loop(path, &by_iteration[by_iteration.len() - 1..]));
            break;
        }
        if let Some(last) = by_iteration.last_mut() {
            last.retain(|o| o.corrected);
        }
        let current = match &view {
            Ok(v) => v.clone(),
            // The corrected source no longer transcodes: Lint/Syntax alone, nothing to correct.
            Err(message) => {
                by_iteration
                    .push(runner::encoding_error_offense(path, cfg, message.clone(), selected).into_iter().collect());
                disabled.clear();
                break;
            }
        };
        let normalised = normalise(&current);
        let raw = (normalised.len() != current.len()).then_some(&*current);
        let (mut offenses, corrector, off) =
            runner::analyze_for_correction(path, display, &normalised, raw, cfg, selected, mode);
        disabled = off;
        for o in offenses.iter_mut().chain(disabled.iter_mut()) {
            o.source = Some(normalised.clone());
        }
        by_iteration.push(offenses);
        match corrector {
            Some(c) => {
                let w: Arc<str> = Arc::from(c.rewrite());
                if w.len() > limit {
                    // The source stays as it was given, with what the first pass found in it.
                    error = Some(infinite_loop(path, &by_iteration[by_iteration.len() - 1..]));
                    by_iteration.truncate(1);
                    by_iteration[0].iter_mut().for_each(|o| o.corrected = false);
                    (written, view) = first.clone();
                    changed = false;
                    break;
                }
                if !changed {
                    first_found = (by_iteration[0].clone(), disabled.clone());
                }
                if crate::source::misreads_raw_bytes(&current, &w) {
                    recoded = true;
                    break;
                }
                view = reread(&w, on_disk);
                written = Some(w);
                changed = true;
            }
            None => break,
        }
    }
    // Nothing is corrected in a file with a syntax error, so one found after a correction is the
    // corrections' own. RuboCop leaves the broken file; here the source stays as it was given.
    let broken = |offenses: &Vec<Offense>| offenses.iter().any(|o| o.cop == "Lint/Syntax");
    let unsaved = if recoded {
        // No later pass: the text no longer says which bytes it stands for.
        Some(("change the source's encoding", 1))
    } else if changed && error.is_none() && by_iteration.last().is_some_and(broken) && !keep_broken_corrections() {
        Some(("leave a syntax error", 2))
    } else {
        None
    };
    // `back`: how many passes from the end the cause is.
    if let Some((what, back)) = unsaved {
        let cause = by_iteration.len().checked_sub(back).map_or(String::new(), |i| cop_names(&by_iteration[i]));
        error = Some(format!(
            "Autocorrection of {} was not saved: it would {what} (caused by {cause})",
            crate::config::ruby_path(path)
        ));
        let mut found;
        (found, disabled) = first_found;
        found.iter_mut().chain(disabled.iter_mut()).for_each(|o| o.corrected = false);
        by_iteration = vec![found];
        (written, view) = first;
        changed = false;
    }
    Pass { offenses: by_iteration.concat(), written, view, changed, error, disabled }
}

/// Autocorrect one file on disk: read, inspect and correct. The caller writes `source` back with
/// `write_source` (in file order, so a failure stops the run before later files change). Err is a
/// read failure, worded as RuboCop's.
pub fn correct_file(
    path: &Path,
    display: &str,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Mode,
) -> Result<Corrected, String> {
    let bytes = std::fs::read(path).map_err(|e| runner::io_error(&e, path))?;
    let mut c = correct_bytes(path, display, bytes.clone(), cfg, selected, mode, true);
    if c.source.is_some() {
        c.read = Some(bytes);
    }
    Ok(c)
}

/// `correct` for a source already decoded (`--lsp` buffers: Ruby strings from JSON are UTF-8, so
/// a magic comment transcodes nothing).
pub fn correct_text(
    path: &Path,
    display: &str,
    text: String,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Mode,
) -> Corrected {
    let text: Arc<str> = Arc::from(text);
    correct(path, display, text.as_bytes(), text.clone(), Some(text.clone()), cfg, selected, mode, false)
}

/// `correct` for a source as read (a file or stdin), transcoded as `runner::inspect_bytes` does.
/// `on_disk`: see `reread`. The corrected source is UTF-8 whatever the encoding, as RuboCop writes it.
pub fn correct_bytes(
    path: &Path,
    display: &str,
    bytes: Vec<u8>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Mode,
    on_disk: bool,
) -> Corrected {
    let inspected = |bytes: Vec<u8>| Corrected {
        report: runner::inspect_bytes(path, display, bytes, cfg, selected),
        source: None,
        error: None,
        read: None,
    };
    match crate::source::reencode(bytes.clone()) {
        crate::source::Reencoded::Text(text) => {
            let written = std::str::from_utf8(&bytes).ok().map(Arc::from);
            correct(path, display, &bytes, Arc::from(text), written, cfg, selected, mode, on_disk)
        }
        crate::source::Reencoded::AsIs(read) => match crate::source::lossless(bytes) {
            Ok(text) => {
                let text: Arc<str> = Arc::from(text);
                correct(path, display, &read, text.clone(), Some(text), cfg, selected, mode, on_disk)
            }
            // ponytail: never rewrite a source that is not valid UTF-8 and has no table; it is only inspected.
            Err(bytes) => inspected(bytes),
        },
        crate::source::Reencoded::Error(..) => inspected(bytes),
    }
}

/// RuboCop's `File.open(path, 'w') { |f| f.write(new) }` (symlinks followed, the file's mode kept,
/// a file it may not write refused), except that a crash or a full disk never leaves the file
/// truncated: the content goes to a temporary file in the same directory, which is renamed over
/// the target. A rename would change more than the content of a hard-linked file or of one owned
/// by someone else, and cannot be done in a directory rbcop may not write; those are written in place.
///
/// Deliberate difference: a file whose canonical path is not under one of `roots` (canonical
/// paths, see `outside_roots`) is refused with PermissionDenied, checked here right before the
/// write. The directories from that root down to the file are then opened one by one without
/// following symlinks, and every later step works relative to the last one (`openat`, `renameat`),
/// so a directory swapped for a symlink after the check fails the write instead of redirecting it.
///
/// Deliberate difference: given the bytes the file held when it was `read`, a file that no longer
/// holds them (changed since, by an editor or another tool during a long run) is left alone and
/// `Ok(false)` returned. Ok(true): written.
// ponytail: extended attributes and ACLs are not copied to the renamed file.
// ponytail: a change between this check and the rename is still overwritten (microseconds, not the run).
#[cfg(unix)]
pub fn write_source(path: &Path, new: &str, read: Option<&[u8]>, roots: &[PathBuf]) -> std::io::Result<bool> {
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::MetadataExt;
    let new = &*crate::source::original(new);
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let target = fs::canonicalize(path)?;
    let Some(root) = roots.iter().find(|r| target.starts_with(r)) else {
        let msg = format!("{} resolves to {}, outside the project", path.display(), target.display());
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, msg));
    };
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(std::io::ErrorKind::InvalidInput.into());
    };
    // A file argument is its own root: start at its directory.
    let base = if *root == target { parent } else { root.as_path() };
    // Search-only descriptors: like path-based `open`/`rename`, the walk needs only execute
    // permission on each directory, not read.
    let mut dir = at::open_dir(base)?;
    for c in parent.strip_prefix(base).unwrap_or(Path::new("")).components() {
        dir = at::open(&dir, c.as_os_str(), at::DIR | libc::O_NOFOLLOW, 0)?;
    }
    // File.open(path, 'w') fails on a file that is not writable; the rename must not get round that.
    let access = if read.is_some() { libc::O_RDWR } else { libc::O_WRONLY };
    let file = at::open(&dir, name, access | libc::O_NOFOLLOW, 0)?;
    let meta = file.metadata()?;
    if let Some(read) = read
        && !holds(&file, read)?
    {
        return Ok(false);
    }
    // SAFETY: geteuid has no preconditions.
    if meta.nlink() == 1 && meta.uid() == unsafe { libc::geteuid() } {
        // An unguessable name, created exclusively (O_EXCL: never an existing file or symlink) and
        // readable by the owner only until it has the file's own group and mode, before any content.
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let tmp = format!(".{}.rbcop-{}-{n}-{nanos:x}.tmp", name.to_string_lossy(), std::process::id());
        let tmp = std::ffi::OsStr::new(&tmp);
        let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW;
        if let Ok(mut f) = at::open(&dir, tmp, flags, 0o600) {
            // The file's group, too (a group rbcop's user is not in cannot be given: write in place).
            if std::os::unix::fs::fchown(&f, None, Some(meta.gid())).is_ok() {
                let written = (|| {
                    f.set_permissions(meta.permissions())?;
                    f.write_all(new)?;
                    at::rename(&dir, tmp, name)
                })();
                if written.is_err() {
                    let _ = at::unlink(&dir, tmp);
                }
                written?;
                WRITTEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(target);
                return Ok(true);
            }
            drop(f);
            let _ = at::unlink(&dir, tmp);
        }
    }
    // In place: the new content over the old before the file is cut to its length, so a full disk
    // or a kill leaves the old content's tail rather than an empty or short file.
    use std::os::unix::fs::FileExt;
    file.write_all_at(new, 0)?;
    file.set_len(new.len() as u64)?;
    file.sync_all()?;
    Ok(true)
}

/// Whether `file` is a regular file holding exactly `read` (no more than one byte past it is read).
fn holds(file: &std::fs::File, read: &[u8]) -> std::io::Result<bool> {
    use std::io::Read;
    if !file.metadata()?.is_file() {
        return Ok(false);
    }
    let mut now = Vec::with_capacity(read.len() + 1);
    Read::take(file, read.len() as u64 + 1).read_to_end(&mut now)?;
    Ok(now == read)
}

/// Whether the file at `real` (a canonical path) still holds `read`, for the check before
/// `write_source`. Never follows a symlink or blocks on a FIFO; a file that cannot be opened or
/// read, or is not a regular file, counts as unchanged, so `write_source` reports it as it did.
#[cfg(unix)]
pub fn unchanged(real: &Path, read: &[u8]) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(real);
    match file {
        Ok(f) if f.metadata().is_ok_and(|m| m.is_file()) => holds(&f, read).unwrap_or(true),
        _ => true,
    }
}

/// Files `write_source` renamed into place, not yet synced.
static WRITTEN: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Syncs, when dropped, the files `write_source` renamed into place and then each of their
/// directories once, so the corrections survive a power loss after the run. Waiting for the disk
/// at each file made `-a` on hundreds of files several times slower; together the filesystem
/// commits many of them at once.
// ponytail: best effort: what cannot be opened or synced is skipped. A power loss during the run can
// leave a file just corrected empty on a filesystem that does not write data before a rename
// (RuboCop never syncs); a crash of rbcop or a full disk cannot.
pub struct SyncWritten;

impl Drop for SyncWritten {
    fn drop(&mut self) {
        let files = std::mem::take(&mut *WRITTEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        let dirs: std::collections::BTreeSet<&Path> = files.iter().filter_map(|f| f.parent()).collect();
        sync_each(&files.iter().map(PathBuf::as_path).collect::<Vec<_>>(), false);
        sync_each(&dirs.into_iter().collect::<Vec<_>>(), true);
    }
}

/// Syncs `paths`, up to 16 at a time. `flush`: also the drive's own cache, where that is a request
/// of its own (macOS); asked for the directories, it covers the files synced before them.
fn sync_each(paths: &[&Path], flush: bool) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..paths.len().min(16) {
            s.spawn(|| {
                while let Some(p) = paths.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let Ok(f) = open_to_sync(p) else { continue };
                    #[cfg(unix)]
                    if !flush {
                        use std::os::fd::AsRawFd;
                        // SAFETY: fsync on a descriptor `f` owns.
                        let _ = unsafe { libc::fsync(f.as_raw_fd()) };
                        continue;
                    }
                    let _ = f.sync_all();
                }
            });
        }
    });
}

/// Never follows a symlink or blocks on a FIFO put there since.
fn open_to_sync(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    options.open(path)
}

/// Create or replace (`append`: append to) `path` with `content`, refusing a file whose directory
/// resolves outside the `roots` (write_roots), a symlink at any step below the root, and an
/// existing file that is not a regular file of the current user with a single link (a hard link
/// to a file elsewhere). A replaced file is written to a new file renamed over it. Returns the
/// open file.
#[cfg(unix)]
pub fn write_contained(path: &Path, content: &[u8], roots: &[PathBuf], append: bool) -> std::io::Result<std::fs::File> {
    use std::io::Write;
    use std::os::unix::fs::MetadataExt;
    let refuse = |what: String| std::io::Error::new(std::io::ErrorKind::PermissionDenied, what);
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let Some(name) = path.file_name() else { return Err(std::io::ErrorKind::InvalidInput.into()) };
    let dir_path = std::fs::canonicalize(parent)?;
    let Some(root) = roots.iter().find(|r| dir_path.starts_with(r)) else {
        return Err(refuse(format!("{} resolves to {}, outside the project", path.display(), dir_path.display())));
    };
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(refuse(format!("{} is a symbolic link", path.display())));
    }
    let mut dir = at::open_dir(root)?;
    for c in dir_path.strip_prefix(root).unwrap_or(Path::new("")).components() {
        dir = at::open(&dir, c.as_os_str(), at::DIR | libc::O_NOFOLLOW, 0)?;
    }
    let create = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW;
    // Opened without truncating (O_NONBLOCK: a FIFO does not hang the open) and checked first.
    let existing = match at::open(&dir, name, libc::O_WRONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK, 0) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut f = at::open(&dir, name, create, 0o666)?;
            f.write_all(content)?;
            return Ok(f);
        }
        Err(e) => return Err(e),
    };
    let meta = existing.metadata()?;
    // SAFETY: geteuid has no preconditions.
    let mine = meta.uid() == unsafe { libc::geteuid() };
    if !meta.file_type().is_file() || meta.nlink() != 1 || !mine {
        return Err(refuse(format!("{} is not a regular file of its own (a link, or another user's)", path.display())));
    }
    if append {
        // The descriptor just checked, switched to appending (no second open by name).
        let mut f = existing;
        at::set_append(&f)?;
        f.write_all(content)?;
        return Ok(f);
    }
    // A new file renamed over the name: whatever the name now points at is replaced, not written.
    drop(existing);
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp = format!(".{}.rbcop-{}-{n}-{nanos:x}.tmp", name.to_string_lossy(), std::process::id());
    let tmp = std::ffi::OsStr::new(&tmp);
    let mut f = at::open(&dir, tmp, create, 0o600)?;
    let written = (|| {
        f.set_permissions(meta.permissions())?;
        f.write_all(content)?;
        f.sync_all()?;
        at::rename(&dir, tmp, name)?;
        at::sync_dir(&dir)
    })();
    if let Err(e) = written {
        let _ = at::unlink(&dir, tmp);
        return Err(e);
    }
    Ok(f)
}

/// Windows: `write_source` by path. The file is canonicalized and checked against the roots as on
/// Unix (no descriptor walk: Windows paths here are not raced through symlinks the way the Unix
/// writer guards against), then, as there, the new content goes to an exclusively created
/// temporary file beside it that replaces it, so a failed write leaves the old file whole. In
/// place when the file has other hard links or cannot be replaced with its permissions kept.
/// Lines end with CRLF (`as_written`).
#[cfg(not(unix))]
pub fn write_source(path: &Path, new: &str, read: Option<&[u8]>, roots: &[PathBuf]) -> std::io::Result<bool> {
    use std::io::{Seek, Write};
    let new = as_written(new);
    let new = &*crate::source::original(&new);
    let target = std::fs::canonicalize(path)?;
    if outside_roots(&target, roots) {
        let msg = format!(
            "{} resolves to {}, outside the project",
            crate::config::ruby_path(path),
            crate::config::ruby_path(&target)
        );
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, msg));
    }
    // Opened for writing as File.open(path, 'w') would be: a read-only file is refused, and the
    // replacement must not get round that.
    let open = || std::fs::OpenOptions::new().read(true).write(true).open(&target);
    let mut file = open()?;
    if let Some(read) = read
        && !holds(&file, read)?
    {
        return Ok(false);
    }
    if windows::links(&file).is_ok_and(|n| n == 1) {
        // No handle of rbcop's on the file being replaced.
        drop(file);
        if windows::replace(&target, new)?.is_none() {
            return Ok(true);
        }
        file = open()?;
    }
    // In place: the new content over the old before the file is cut to its length.
    file.seek(std::io::SeekFrom::Start(0))?;
    file.write_all(new)?;
    file.set_len(new.len() as u64)?;
    file.sync_all()?;
    Ok(true)
}

/// Windows: `unchanged` by path.
#[cfg(not(unix))]
pub fn unchanged(real: &Path, read: &[u8]) -> bool {
    match std::fs::File::open(real) {
        Ok(f) if f.metadata().is_ok_and(|m| m.is_file()) => holds(&f, read).unwrap_or(true),
        _ => true,
    }
}

/// Windows: `write_contained` by path, with the same root, symlink and hard link checks.
#[cfg(not(unix))]
pub fn write_contained(path: &Path, content: &[u8], roots: &[PathBuf], append: bool) -> std::io::Result<std::fs::File> {
    use std::io::Write;
    let refuse = |what: String| std::io::Error::new(std::io::ErrorKind::PermissionDenied, what);
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if path.file_name().is_none() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let dir_path = std::fs::canonicalize(parent)?;
    if outside_roots(&dir_path, roots) {
        return Err(refuse(format!(
            "{} resolves to {}, outside the project",
            crate::config::ruby_path(path),
            crate::config::ruby_path(&dir_path)
        )));
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(refuse(format!("{} is a symbolic link", crate::config::ruby_path(path))));
    }
    let target = dir_path.join(path.file_name().unwrap());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).append(append);
    let mut existing = match options.open(&target) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut f = options.create_new(true).open(&target)?;
            f.write_all(content)?;
            return Ok(f);
        }
        Err(e) => return Err(e),
    };
    if !existing.metadata()?.is_file() || windows::links(&existing)? != 1 {
        return Err(refuse(format!(
            "{} is not a regular file of its own (a link, or another user's)",
            crate::config::ruby_path(path)
        )));
    }
    if append {
        existing.write_all(content)?;
        return Ok(existing);
    }
    drop(existing);
    match windows::replace(&target, content)? {
        None => options.open(&target),
        Some(e) => Err(e),
    }
}

/// Windows: what the two writers above need beyond std.
#[cfg(not(unix))]
mod windows {
    use std::fs::{self, File, OpenOptions};
    use std::io::{Error, Result, Write};
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        /// `info` is a BY_HANDLE_FILE_INFORMATION: 13 DWORDs, nNumberOfLinks the eleventh.
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut [u32; 13]) -> i32;
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }

    /// How many hard links the open file has.
    pub fn links(file: &File) -> Result<u32> {
        let mut info = [0u32; 13];
        // SAFETY: an open handle, and a buffer the size and alignment of the struct.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(Error::last_os_error());
        }
        Ok(info[10])
    }

    /// Puts `content` in the existing file `target` (a canonical path) through a new file beside
    /// it. ReplaceFileW, unlike a rename, keeps the old file's permissions, attributes and
    /// alternate streams. Ok(Some(error)): the old file could not be replaced and is untouched.
    /// Err: the content could not be written (the old file is untouched), or the old file is gone
    /// and the content stays in the new one.
    pub fn replace(target: &Path, content: &[u8]) -> Result<Option<Error>> {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let Some(name) = target.file_name() else { return Err(std::io::ErrorKind::InvalidInput.into()) };
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let tmp = format!(".{}.rbcop-{}-{n}-{nanos:x}.tmp", name.to_string_lossy(), std::process::id());
        let tmp = target.with_file_name(tmp);
        let mut f = match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(e) => return Ok(Some(e)),
        };
        let written = f.write_all(content).and_then(|()| f.sync_all());
        // No handle of rbcop's on either file.
        drop(f);
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
        let (to, from, null) = (wide(target), wide(&tmp), std::ptr::null_mut());
        // SAFETY: two NUL-terminated strings alive for the call; the other pointers may be null.
        if unsafe { ReplaceFileW(to.as_ptr(), from.as_ptr(), std::ptr::null(), 0, null, null) } != 0 {
            return Ok(None);
        }
        let e = Error::last_os_error();
        // ERROR_UNABLE_TO_MOVE_REPLACEMENT: the old file is removed, the new one not yet renamed.
        if matches!(target.try_exists(), Ok(false)) {
            return fs::rename(&tmp, target).map(|()| None);
        }
        let _ = fs::remove_file(&tmp);
        Ok(Some(e))
    }
}

/// `openat`, `renameat` and `unlinkat` relative to an open directory (also the result cache's).
#[cfg(unix)]
pub mod at {
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io::{Error, Result};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;

    fn c(name: &OsStr) -> Result<CString> {
        Ok(CString::new(name.as_bytes())?)
    }

    /// Directory flags for a descriptor used only as the base of `*at` calls.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub const DIR: libc::c_int = libc::O_PATH | libc::O_DIRECTORY;
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    pub const DIR: libc::c_int = libc::O_SEARCH | libc::O_DIRECTORY;
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd"
    )))]
    pub const DIR: libc::c_int = libc::O_RDONLY | libc::O_DIRECTORY;

    pub fn open_dir(path: &std::path::Path) -> Result<File> {
        let path = c(path.as_os_str())?;
        // SAFETY: a NUL-terminated string alive for the call.
        let fd = check(unsafe { libc::open(path.as_ptr(), DIR | libc::O_CLOEXEC) })?;
        // SAFETY: `fd` was just returned by open and is owned by nothing else.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn check(r: libc::c_int) -> Result<libc::c_int> {
        if r < 0 { Err(Error::last_os_error()) } else { Ok(r) }
    }

    pub fn open(dir: &File, name: &OsStr, flags: libc::c_int, mode: libc::mode_t) -> Result<File> {
        let name = c(name)?;
        // SAFETY: `dir` is an open descriptor and `name` a NUL-terminated string, both alive for
        // the call; the mode is passed promoted to c_uint, as the variadic argument expects.
        let fd = check(unsafe {
            libc::openat(dir.as_raw_fd(), name.as_ptr(), flags | libc::O_CLOEXEC, libc::c_uint::from(mode))
        })?;
        // SAFETY: `fd` was just returned by openat and is owned by nothing else.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    /// `fcntl(F_SETFL)`: O_APPEND on, O_NONBLOCK off.
    pub fn set_append(f: &File) -> Result<()> {
        let fd = f.as_raw_fd();
        // SAFETY: fcntl on an open descriptor owned by `f`.
        let flags = check(unsafe { libc::fcntl(fd, libc::F_GETFL) })?;
        // SAFETY: as above.
        check(unsafe { libc::fcntl(fd, libc::F_SETFL, (flags | libc::O_APPEND) & !libc::O_NONBLOCK) }).map(drop)
    }

    pub fn rename(dir: &File, from: &OsStr, to: &OsStr) -> Result<()> {
        let (from, to) = (c(from)?, c(to)?);
        let d = dir.as_raw_fd();
        // SAFETY: an open descriptor and two NUL-terminated strings, all alive for the call.
        check(unsafe { libc::renameat(d, from.as_ptr(), d, to.as_ptr()) }).map(drop)
    }

    /// fsync the directory `dir` (a search-only descriptor cannot be synced on Linux, so `.` is
    /// opened again for reading), making a rename in it durable. Skipped where the directory cannot
    /// be read or its filesystem does not sync directories.
    pub fn sync_dir(dir: &File) -> Result<()> {
        let Ok(d) = open(dir, OsStr::new("."), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0) else {
            return Ok(());
        };
        match d.sync_all() {
            Err(e) if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOTSUP | libc::EROFS)) => Ok(()),
            r => r,
        }
    }

    pub fn unlink(dir: &File, name: &OsStr) -> Result<()> {
        let name = c(name)?;
        // SAFETY: an open descriptor and a NUL-terminated string, both alive for the call.
        check(unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) }).map(drop)
    }
}

/// Whether the canonical path `target` lies outside every root: canonical directories (the
/// working directory, directory arguments) and canonical files (file arguments, matched exactly).
pub fn outside_roots(target: &Path, roots: &[PathBuf]) -> bool {
    !roots.iter().any(|r| target.starts_with(r))
}

/// `write_source`'s roots for a run: the working directory and each command-line path, canonical.
pub fn write_roots(cwd: &Path, args: &[PathBuf]) -> Vec<PathBuf> {
    std::iter::once(cwd.to_path_buf())
        .chain(args.iter().map(|a| crate::config::expand_path(a, cwd)))
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .collect()
}

/// `write_roots` of the command-line run in progress, for `set_mode`.
static MODE_ROOTS: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

pub fn allow_modes_in(roots: &[PathBuf]) {
    *MODE_ROOTS.write().unwrap_or_else(|e| e.into_inner()) = roots.to_vec();
}

/// `--diff`: files keep their modes too.
pub static KEEP_MODES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// chmod for a correction that is not a source edit. As `write_source`, never outside the project.
#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if KEEP_MODES.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Ok(real) = std::fs::canonicalize(path) else { return };
    if !outside_roots(&real, &MODE_ROOTS.read().unwrap_or_else(|e| e.into_inner())) {
        let _ = std::fs::set_permissions(&real, std::fs::Permissions::from_mode(mode));
    }
}

fn infinite_loop(path: &Path, iterations: &[Vec<Offense>]) -> String {
    let cause: Vec<String> = iterations.iter().map(|offenses| cop_names(offenses)).collect();
    format!("Infinite loop detected in {} and caused by {}", crate::config::ruby_path(path), cause.join(" -> "))
}

/// The offenses' cops, comma separated.
fn cop_names(offenses: &[Offense]) -> String {
    // InfiniteCorrectionLoop maps the team's offenses to cop names: the team reports per
    // cop, in registry (registration) order; Registry#sort! only runs for --show-cops, so
    // cop/style.rb lists Style/MissingElse after Style/RedundantAssignment.
    let mut names: Vec<&str> = offenses.iter().map(|o| o.cop).collect();
    names.sort_by_key(|n| (registry_index(n), *n));
    names.dedup();
    names.join(", ")
}

/// The tests and gates that compare corrected files with RuboCop's keep the broken ones too.
fn keep_broken_corrections() -> bool {
    std::env::var_os("RBCOP_TEST_KEEP_BROKEN").is_some()
}

/// Line/column lookups for offenses of a file's sources (one per -A iteration), with each
/// source's line starts indexed once: rescanning the source per offense made -A quadratic in the
/// number of corrections.
#[derive(Default)]
struct Lines(HashMap<usize, Vec<usize>>);

impl Lines {
    fn line_col(&mut self, o: &Offense, off: usize) -> (usize, usize) {
        let text = o.source.as_deref().unwrap_or("");
        let starts = self.0.entry(text.as_ptr() as usize).or_insert_with(|| line_starts(text));
        line_col_at(text, starts, off)
    }
}

/// `offenses.flatten.uniq` then `sort`: Offense equality and order are by
/// (line, column, cop name, message, severity).
fn uniq_sorted(offenses: Vec<Offense>) -> Vec<Offense> {
    let mut lines = Lines::default();
    let mut key = |o: &Offense| {
        let (line, col) = lines.line_col(o, o.start);
        (line, col, o.cop, o.message.clone(), o.severity)
    };
    let mut seen = HashSet::new();
    let mut out: Vec<(_, Offense)> =
        offenses.into_iter().map(|o| (key(&o), o)).filter(|(k, _)| seen.insert(k.clone())).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, o)| o).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(src: &Arc<str>, edit: impl FnOnce(&mut Corrector)) -> Corrector {
        let mut c = Corrector::new(src.clone());
        edit(&mut c);
        c
    }

    /// InfiniteCorrectionLoop lists each iteration's cops in team order, which is registry
    /// (registration) order: RuboCop 1.92.2 on discourse script/bulk_import/phpbb_postgresql.rb
    /// (all cops, -A) prints `... -> Layout/LineLength, Layout/RedundantLineBreak,
    /// Style/RedundantAssignment, Style/MissingElse`.
    #[test]
    fn infinite_loop_names_cops_in_registry_order() {
        let offense = |cop: &'static str| Offense {
            start: 0,
            end: 0,
            cop,
            message: String::new(),
            severity: crate::cop::Severity::Convention,
            correctable: true,
            global: false,
            corrected: true,
            source: None,
            disabled: false,
            justification: None,
            todo: false,
            edits: None,
        };
        let iterations = vec![
            vec![offense("Layout/DefEndAlignment")],
            vec![offense("Style/Semicolon"), offense("Layout/TrailingWhitespace"), offense("Style/Semicolon")],
            vec![offense("Style/MissingElse"), offense("Style/RedundantAssignment"), offense("Layout/LineLength")],
        ];
        assert_eq!(
            infinite_loop(Path::new("/p/t.rb"), &iterations),
            "Infinite loop detected in /p/t.rb and caused by Layout/DefEndAlignment -> Layout/TrailingWhitespace, \
             Style/Semicolon -> Layout/LineLength, Style/RedundantAssignment, Style/MissingElse"
        );
    }

    #[test]
    fn growth_limit_leaves_room_for_real_corrections() {
        assert_eq!(growth_limit(0), 1 << 20);
        assert_eq!(growth_limit(10_000), 1_000_000 + (1 << 20));
        assert_eq!(growth_limit(usize::MAX), usize::MAX);
    }

    #[test]
    fn collate_follows_registry_order_clobbering_and_incompatibility() {
        let src: Arc<str> = Arc::from("abcdef");
        // Registry order, not argument order: Layout/TrailingWhitespace merges before
        // Style/NilComparison, so the clobbering NilComparison edit is the one dropped.
        let by_cop = vec![
            ("Style/NilComparison", fix(&src, |c| c.replace(1, 2, "Y"))),
            ("Layout/TrailingWhitespace", fix(&src, |c| c.replace(1, 2, "X"))),
            ("Layout/IndentationStyle", fix(&src, |c| c.remove(4, 5))),
        ];
        assert_eq!(collate(by_cop, src.clone()).unwrap().rewrite(), "aXcdf");
        // Layout/EmptyLineBetweenDefs is autocorrect_incompatible_with Layout/EmptyLines.
        let by_cop = vec![
            ("Layout/EmptyLines", fix(&src, |c| c.remove(0, 1))),
            ("Layout/EmptyLineBetweenDefs", fix(&src, |c| c.remove(5, 6))),
        ];
        assert_eq!(collate(by_cop, src.clone()).unwrap().rewrite(), "abcde");
        // RuboCop 1.92.2: either side's list counts, so a later cop that lists an earlier merged
        // one is skipped too (Layout/FirstArgumentIndentation lists Layout/ArgumentAlignment).
        let by_cop = vec![
            ("Layout/ArgumentAlignment", fix(&src, |c| c.remove(0, 1))),
            ("Layout/FirstArgumentIndentation", fix(&src, |c| c.remove(5, 6))),
        ];
        assert_eq!(collate(by_cop, src.clone()).unwrap().rewrite(), "bcdef");
        assert!(collate(vec![("Layout/EmptyLines", fix(&src, |_| {}))], src).is_none());
    }

    /// Windows: a file keeps its own permissions and its other hard links, and no temporary file
    /// stays behind, whichever writer replaces it.
    #[test]
    #[cfg(windows)]
    fn windows_writers_keep_permissions_and_links() {
        let dir = std::env::temp_dir().join(format!("rbcop write source {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let roots = [std::fs::canonicalize(&dir).unwrap()];
        let file = dir.join("x.rb");
        std::fs::write(&file, "old\n").unwrap();
        // An entry the directory does not give its files: Everyone (S-1-1-0) may read.
        let icacls = |args: &[&str]| {
            let out = std::process::Command::new("icacls").arg(&file).args(args).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let before = icacls(&[]);
        icacls(&["/grant", "*S-1-1-0:(R)"]);
        let granted = icacls(&[]);
        assert_ne!(before, granted);
        assert!(write_source(&file, "new\n", Some(b"old\n"), &roots).unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"new\r\n");
        assert_eq!(icacls(&[]), granted);
        drop(write_contained(&file, b"todo\n", &roots, false).unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"todo\n");
        assert_eq!(icacls(&[]), granted);
        drop(write_contained(&file, b"more\n", &roots, true).unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"todo\nmore\n");
        drop(write_contained(&dir.join("new.yml"), b"n\n", &roots, false).unwrap());
        assert_eq!(std::fs::read(dir.join("new.yml")).unwrap(), b"n\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "temp file left behind");
        // A hard-linked file is written in place: both names see the new, shorter content.
        let link = dir.join("y.rb");
        std::fs::hard_link(&file, &link).unwrap();
        assert!(write_source(&file, "z\n", None, &roots).unwrap());
        assert_eq!(std::fs::read(&link).unwrap(), b"z\r\n");
        let err = write_contained(&file, b"no\n", &roots, false).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read(&link).unwrap(), b"z\r\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn write_source_keeps_mode_and_refuses_outside_roots() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rbcop-write-source-{}", std::process::id()));
        let sub = dir.join("a/b");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("x.rb");
        std::fs::write(&file, "old\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        let root = std::fs::canonicalize(&dir).unwrap();
        write_source(&file, "new\n", None, std::slice::from_ref(&root)).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new\n");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(std::fs::read_dir(&sub).unwrap().count(), 1, "temp file left behind");
        // A file argument is its own root.
        write_source(&file, "again\n", None, &[std::fs::canonicalize(&file).unwrap()]).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "again\n");
        let err = write_source(&file, "no\n", None, &[root.join("elsewhere")]).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        // A hard-linked file is written in place: both names see the new, shorter content.
        let link = sub.join("y.rb");
        std::fs::hard_link(&file, &link).unwrap();
        write_source(&file, "z\n", None, std::slice::from_ref(&root)).unwrap();
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "z\n");
        // Checked against what was read (which reads the file), then written from the start.
        std::fs::write(&file, "longer old\n").unwrap();
        assert!(write_source(&file, "s\n", Some(b"longer old\n"), std::slice::from_ref(&root)).unwrap());
        assert_eq!(std::fs::read(&link).unwrap(), b"s\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
