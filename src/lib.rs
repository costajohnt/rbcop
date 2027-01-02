//! rbcop: a RuboCop-compatible Ruby linter on Prism.
//!
//! ```
//! use std::path::Path;
//!
//! let yaml = "AllCops:\n  NewCops: enable\n";
//! let config = rbcop::Config::from_yaml(yaml, Path::new("/app/.rubocop.yml"))?;
//! let report = rbcop::lint(b"x = [1,2]\n", Path::new("/app/a.rb"), &config);
//! let comma = report.offenses.iter().find(|o| o.cop == "Layout/SpaceAfterComma").unwrap();
//! assert_eq!(&report.text[comma.start..comma.end], ",");
//! # Ok::<(), String>(())
//! ```
//!
//! To lint with cops of your own, implement [`Cop`](cop::Cop), describe them in a [`Plugin`] and
//! [`register`] it: for the calls above, or for a command line of your own with [`cli::main`].
//! [docs/custom-cops.md] walks through one, and [`testing`] tests it.
//!
//! [docs/custom-cops.md]: https://github.com/costajohnt/rbcop/blob/master/docs/custom-cops.md
//!
//! Any release before 1.0 may change this API, so pin an exact version.
//!
//! What a host should know:
//!
//! - Each call of [`lint`] or [`autocorrect()`] runs on a thread it starts, with a stack for deeply
//!   nested Ruby. To use several cores, call them from a worker pool.
//! - A cop that fails on a file is caught as a panic, so do not build with `panic = "abort"`.
//!   The default panic hook prints it unless the host sets its own.
//! - A few Rails and Sorbet cops read files under the working directory (`db/schema.rb`,
//!   `config/database.yml`, `Gemfile.lock`), some of them once per process, whatever the config.
//! - The build needs a C compiler and libclang. A build that has another version of Prism cannot
//!   link rbcop.

// The command line's modules (src/cli) name the crate as a program using it does.
extern crate self as rbcop;

mod api;
#[doc(hidden)]
pub mod ast;
#[doc(hidden)]
pub mod autocorrect;
#[doc(hidden)]
pub mod autogen;
pub mod cli;
#[doc(hidden)]
pub mod config;
pub mod cop;
#[doc(hidden)]
pub mod cops;
#[doc(hidden)]
pub mod directives;
#[doc(hidden)]
pub mod encoding;
#[doc(hidden)]
pub mod formatter;
#[doc(hidden)]
pub mod helpers;
#[doc(hidden)]
mod legacy_escapes;
pub mod legacy_syntax;
#[doc(hidden)]
pub mod node_kind;
mod plugin;
pub mod prelude;
#[doc(hidden)]
pub mod project_index;
#[doc(hidden)]
pub mod runner;
#[doc(hidden)]
pub mod source;
#[doc(hidden)]
pub mod syntax;
#[doc(hidden)]
pub mod targets;
pub mod testing;
#[doc(hidden)]
pub mod token_kind;
#[doc(hidden)]
pub mod unified_diff;
#[doc(hidden)]
pub mod yaml;

pub use api::{Config, CopInfo, Fixed, Report, autocorrect, cops, lint};
pub use autocorrect::Mode;
pub use cop::{Offense, Registered, Severity};
pub use plugin::{Plugin, register};
pub use ruby_prism;

/// `--no-ruby` / `RBCOP_NO_RUBY=1` (#771): rbcop starts no `ruby`, `rubocop` or `bundle`. What
/// needs Ruby fails with `refuse`'s error; the RuboCop fallback is skipped and reported instead
/// (src/cli/fallback.rs). Either wins over RBCOP_FALLBACK, `=1` included.
#[doc(hidden)]
pub mod no_ruby {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    static FLAG: AtomicBool = AtomicBool::new(false);
    static CLIENT_WROTE: AtomicBool = AtomicBool::new(false);
    const PREFIX: &str = "rbcop: --no-ruby: ";
    const MCP_PREFIX: &str = "rbcop: --mcp: ";

    /// `--no-ruby` was given.
    pub fn set() {
        FLAG.store(true, Relaxed);
    }

    /// An `--mcp` client is about to write code of its own: a config not read yet may load that file
    /// (ERB with a `require`), so no more Ruby starts in this process.
    pub fn client_wrote() {
        CLIENT_WROTE.store(true, Relaxed);
    }

    pub fn on() -> bool {
        FLAG.load(Relaxed) || std::env::var_os("RBCOP_NO_RUBY").is_some_and(|v| !says_off(&v))
    }

    /// Any other value turns Ruby off: a typo must not leave it running.
    pub fn says_off(v: &std::ffi::OsStr) -> bool {
        ["", "0", "false", "no", "off"].iter().any(|off| v.eq_ignore_ascii_case(off))
    }

    /// Err when Ruby is off, for what would start it (`what` names it).
    pub fn refuse(what: &str) -> Result<(), String> {
        if on() {
            return Err(format!("{PREFIX}{what} needs Ruby, which --no-ruby (or RBCOP_NO_RUBY=1) forbids"));
        }
        if CLIENT_WROTE.load(Relaxed) {
            return Err(format!(
                "{MCP_PREFIX}{what} needs Ruby, which could load the code this server wrote for its client; \
                 restart the server to allow it"
            ));
        }
        Ok(())
    }

    /// `e` is `refuse`'s error.
    pub fn refused(e: &str) -> bool {
        e.starts_with(PREFIX) || e.starts_with(MCP_PREFIX)
    }
}
