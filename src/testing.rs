//! Tests for a [`Plugin`]'s cops, written as RuboCop's `expect_offense` specs are.
//!
//! ```
//! # use rbcop::{Plugin, Registered, prelude::*};
//! # struct NoSleep;
//! # impl Cop for NoSleep {
//! #     fn kinds(&self) -> &'static [usize] { &[kind::CALL_NODE] }
//! #     fn restrict_on_send(&self) -> &'static [&'static str] { &["sleep"] }
//! #     fn on_node(&self, cx: &mut Cx, node: &Node) {
//! #         let (start, end) = send_range(&node.as_call_node().unwrap());
//! #         cx.add(start, end, "Do not sleep.");
//! #     }
//! # }
//! # const ACME: Plugin = Plugin {
//! #     name: "rubocop-acme", version: "1.0.0", default_yml: "Acme/NoSleep:\n  Enabled: true\n",
//! #     cops: &[Registered { name: "Acme/NoSleep", cop: &NoSleep }],
//! # };
//! use rbcop::testing::CopTest;
//!
//! let cop = CopTest::new(&ACME, "Acme/NoSleep");
//! cop.expect_offense("\
//! def call
//!   sleep 1
//!   ^^^^^^^ Do not sleep.
//! end
//! ");
//! cop.expect_no_offenses("wait 1\n");
//! ```

use crate::Mode;
use crate::api::{Config, Report, autocorrect, lint};
use crate::plugin::{Plugin, register};
use std::path::PathBuf;

/// One cop, run alone as `--only` runs it. The `expect_` methods panic when it does otherwise.
pub struct CopTest {
    plugin: &'static str,
    cop: String,
    yaml: String,
    path: PathBuf,
}

impl CopTest {
    /// A test of `cop`, whose `plugin` this [`register`]s. Tests that use several plugins must
    /// register them all in one call first.
    ///
    /// # Panics
    ///
    /// When the plugin does not register, or has no such cop.
    #[track_caller]
    pub fn new(plugin: &Plugin, cop: &str) -> CopTest {
        if let Err(e) = register(&[*plugin]) {
            panic!("{e}");
        }
        assert!(plugin.cops.iter().any(|c| c.name == cop), "{} has no cop {cop}", plugin.name);
        CopTest { plugin: plugin.name, cop: cop.into(), yaml: String::new(), path: "example.rb".into() }
    }

    /// The `.rubocop.yml` to run with, without its `plugins:`: `"Acme/NoSleep:\n  Max: 3\n"`.
    #[must_use]
    pub fn config(mut self, yaml: &str) -> CopTest {
        self.yaml = yaml.into();
        self
    }

    /// The source's path in the project, `example.rb` by default. A cop with an `Include` needs one
    /// that matches: the `expect_` methods panic when the config keeps the cop from the file.
    #[must_use]
    pub fn path(mut self, path: &str) -> CopTest {
        self.path = path.into();
        self
    }

    /// Runs the cop on `annotated` without its annotation lines, and expects the offenses they
    /// describe: `^^^ message` under the columns of the offense's first line, `^{}` for an empty
    /// range. `[...]` ends a message that goes on.
    #[track_caller]
    pub fn expect_offense(&self, annotated: &str) {
        let (source, expected) = parse(annotated);
        assert!(!expected.is_empty(), "{}: no `^^^ message` line; use expect_no_offenses", self.cop);
        let report = lint(source.as_bytes(), &self.file(), &self.load());
        let found = annotations(&report);
        let same = expected.len() == found.len() && expected.iter().zip(&found).all(|(e, f)| matches(e, f));
        assert!(
            same,
            "{}: expected\n\n{}\nbut found\n\n{}",
            self.cop,
            annotate(&source, &expected),
            annotate(&source, &found)
        );
    }

    /// Expects nothing of `source`.
    #[track_caller]
    pub fn expect_no_offenses(&self, source: &str) {
        let found = annotations(&lint(source.as_bytes(), &self.file(), &self.load()));
        assert!(found.is_empty(), "{}: expected no offenses but found\n\n{}", self.cop, annotate(source, &found));
    }

    /// [`expect_offense`](CopTest::expect_offense), then expects `-A` with this cop to turn the
    /// source into `corrected`.
    #[track_caller]
    pub fn expect_correction(&self, annotated: &str, corrected: &str) {
        self.expect_offense(annotated);
        let (source, _) = parse(annotated);
        let fixed = autocorrect(source.as_bytes(), &self.file(), &self.load(), Mode::All);
        failures(&fixed.report);
        let found = fixed.source.unwrap_or(source);
        assert!(found == corrected, "{}: expected the correction\n\n{corrected}\nbut found\n\n{found}", self.cop);
    }

    fn file(&self) -> PathBuf {
        PathBuf::from("/project").join(&self.path)
    }

    #[track_caller]
    fn load(&self) -> Config {
        let yaml = format!("plugins:\n  - {}\n{}", self.plugin, self.yaml);
        let config = match Config::only(&yaml, "/project/.rubocop.yml".as_ref(), &self.cop) {
            Ok(config) => config,
            Err(e) => panic!("{}: {e}", self.cop),
        };
        assert!(config.warnings().is_empty(), "{}: {}", self.cop, config.warnings().join("\n"));
        assert!(
            config.inspects(&self.cop, &self.file()),
            "{} does not run on {}: see its Include, Exclude and target Ruby, and CopTest::path",
            self.cop,
            self.path.display()
        );
        config
    }
}

/// A 1-based line and the annotation under it.
type Annotation = (usize, String);

/// The source without its annotation lines, and the annotations (AnnotatedSource.parse).
fn parse(annotated: &str) -> (String, Vec<Annotation>) {
    let (mut source, mut found, mut line) = (String::new(), Vec::new(), 0);
    for l in annotated.split_inclusive('\n') {
        let text = l.trim_start();
        if text.starts_with('^') {
            found.push((line, l.trim_end_matches('\n').into()));
        } else {
            source.push_str(l);
            line += 1;
        }
    }
    found.sort();
    (source, found)
}

/// What `report` found, as annotations (AnnotatedSource#with_offense_annotations).
#[track_caller]
fn annotations(report: &Report) -> Vec<Annotation> {
    failures(report);
    let mut out: Vec<Annotation> = crate::formatter::offenses(&report.text, &report.offenses, |o| o.message.clone())
        .iter()
        .map(|o| {
            // Offense#column_length: an offense of several lines is marked to the end of its first.
            let length = match o.line == o.last_line {
                true => o.last_column - o.column,
                false => o.source_line.chars().count() - o.column,
            };
            let carets = if length == 0 { "^{}".into() } else { "^".repeat(length) };
            (o.line, format!("{}{carets} {}", " ".repeat(o.column), o.message))
        })
        .collect();
    out.sort();
    out
}

/// A cop that panicked reports nothing: that is no pass.
#[track_caller]
fn failures(report: &Report) {
    assert!(report.errors.is_empty(), "{}", report.errors.join("\n"));
}

fn matches((line, expected): &Annotation, (found_line, found): &Annotation) -> bool {
    line == found_line
        && match expected.strip_suffix("[...]") {
            Some(start) => found.starts_with(start),
            None => expected == found,
        }
}

fn annotate(source: &str, annotations: &[Annotation]) -> String {
    let mut out = String::new();
    // Line 0: annotations above the first line, a mistake in the test.
    for (i, l) in std::iter::once("").chain(source.split_inclusive('\n')).enumerate() {
        out.push_str(l);
        if !l.is_empty() && !l.ends_with('\n') {
            out.push('\n');
        }
        for (_, a) in annotations.iter().filter(|(line, _)| *line == i) {
            out.push_str(a);
            out.push('\n');
        }
    }
    out
}
