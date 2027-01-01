//! Shared by the integration tests: a Command whose environment cannot change rbcop's output.

use std::ffi::OsStr;
use std::process::Command;

/// Output as text, each byte that is no UTF-8 as `\xE3`: a lossy reading would make them all alike.
#[allow(dead_code)] // Not in every test that has this module.
pub fn visible(bytes: &[u8]) -> String {
    let chunks = bytes.utf8_chunks();
    chunks.map(|c| format!("{}{}", c.valid(), c.invalid().escape_ascii())).collect()
}

/// `program` with every variable rbcop reads (src/cli, src/config, src/formatter) cleared, and
/// HOME pointed at a directory that does not exist so no user-level .rubocop.yml is picked up.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    // RubyGems installs a `.bat` there, which Command only finds by its full name.
    let windows_rubocop = cfg!(windows) && program == "rubocop";
    let mut cmd = Command::new(if windows_rubocop { OsStr::new("rubocop.bat") } else { program });
    for var in [
        "RUBOCOP_OPTS",
        "RUBOCOP_TARGET_RUBY_VERSION",
        "CLICOLOR_FORCE",
        "TERM",
        "RUBY_PROGRESS_BAR_LENGTH",
        "RBCOP_DEBUG",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "RUBOCOP_CACHE_ROOT",
        "RBCOP_FALLBACK",
        "RBCOP_RUBOCOP",
        "RBCOP_NO_RUBY",
        "RBCOP_VERSION_NOTICE",
        "RUBOCOP_CACHE_ROOT",
        "XDG_CACHE_HOME",
        // rubocop-sorbet's TargetSorbetVersion cops find the lockfile like Bundler.
        "BUNDLE_GEMFILE",
        "BUNDLE_LOCKFILE",
    ] {
        cmd.env_remove(var);
    }
    cmd.env("HOME", "/nonexistent-rbcop-test-home");
    // Recorded on Linux: LF is the native line ending. Tests of the platform's own remove this.
    cmd.env("RBCOP_TEST_LF", "1");
    // RuboCop writes corrections that break the syntax, and the recordings hold them.
    cmd.env("RBCOP_TEST_KEEP_BROKEN", "1");
    // The RuboCop fallback runs by default when a RuboCop is found; tests opt in (tests/fallback.rs).
    cmd.env("RBCOP_FALLBACK", "0");
    cmd
}
