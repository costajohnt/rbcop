# rbcop

Rust reimplementation of RuboCop 1.92.2 on Prism. Target is byte-identical output
to RuboCop (offenses, ranges, messages, `[Correctable]`, autocorrect, formatters,
exit status). `README.md` covers install, usage, parity and speed.

## Build / gates
- `cargo build --release` (Rust 1.95+; rust-toolchain.toml pins the toolchain CI uses). Binary: `target/release/rbcop`.
- Builds against the patched `vendor/ruby-prism` (package `rbcop-ruby-prism`) and `vendor/rubydex`
  (package `rbcop-rubydex`), both workspace members.
- `scripts/ci.sh` is the gate: `cargo fmt --check`,
  `cargo clippy --release --all-targets --no-deps -- -D warnings`, `cargo build --release`,
  `cargo test --release`. With `RBCOP_CORPUS` and `RBCOP_ORACLE` set it also runs
  `check-cops.sh all`, `check-cold.sh`, `check-plugins.sh`, `check-generated.sh`,
  `check-cache.sh` (mastodon) and `check-autocorrect-all.sh` (`LIMIT=100`). Prints `ci: ok at <sha>`.
- `.github/workflows/ci.yml` runs the fast tier of `scripts/ci.sh` on pull requests and pushes
  to master; the corpus tier runs only on the CI host. `.github/workflows/release.yml` is
  `workflow_dispatch` only. Run `scripts/ci.sh` before pushing.
- `cargo test` replays recorded RuboCop output (`tests/spec_corpus`, `tests/scenarios`,
  `tests/formatters`, `tests/show_cops`, `tests/autocorrect`). Recording scripts and
  the oracle/cold/autocorrect gates need RuboCop 1.92.2 on PATH
  (on the CI host `RUBOCOP=~/rubocop-1.92.2/bin/rubocop`; scripts take `$RUBOCOP`). Each script's header documents
  its arguments.

## Docs to read first
- `docs/porting-cops.md`: how a cop is ported and checked, corpus and oracle layout.
- `docs/rubocop-config-semantics.md`: config rules `src/config/` follows.
- `docs/known-gaps.md`: why files are in `scripts/*-skip.txt`.
- `docs/plugins.md`, `docs/migration.md`, `docs/releasing.md`.
- `docs/upgrading-rubocop.md`: moving the target to a new RuboCop release (#299).

## Rules
- RuboCop is the oracle. When unsure what a cop should do, run RuboCop 1.92.2.
- Releases: follow `docs/releasing.md`. Checksums in `packaging/checksums/X.Y.Z.sha256`
  are committed before the tag; never rebuild archives between committing checksums
  and uploading.
- Other sessions work in this repo via `.claude/worktrees/`. Use your own worktree.
