# Contributing to rbcop

rbcop's output has to match RuboCop's, byte for byte, at the version it targets (`RUBOCOP_VERSION` in
`src/config/mod.rs`). RuboCop decides what is right, even where its answer looks odd. A difference is
a bug, unless [docs/known-gaps.md](docs/known-gaps.md) lists it as deliberate.

## Finding something to work on

- [`good first issue`](https://github.com/costajohnt/rbcop/labels/good%20first%20issue): small, with the
  file, the cause and the expected result written down.
- [`help wanted`](https://github.com/costajohnt/rbcop/labels/help%20wanted): larger, or needs some digging.

Comment on the issue before you start, so two people don't do the same work. If part of it is unclear, ask
there. For something larger that has no issue yet, open one first.

## What to expect

- I aim to reply to every issue and pull request within two days. If you've waited a week, comment on it. A
  reminder is welcome.
- A review says what has to change before merging. I may fix small leftovers myself afterwards.
- If I can't take a change, I'll tell you why.
- AI tools are fine, and I use them too. Read and run the change yourself first, and say what you tested.
- Release notes credit the people whose changes are in them.

## Reporting a difference

Open an issue with the config, the source, and what each tool prints. The smallest source that shows
it is the most useful part. The issue template asks for these.

Please open an issue before you start on something large: a new formatter, a change to the public
library API, a parser upgrade, or a new plugin.

## Setup

Fork the repository and clone your fork. You need:

- Rust: `rustup` reads the toolchain from `rust-toolchain.toml`.
- A C compiler and libclang (`libclang-dev` on Debian and Ubuntu).
- To record fixtures: the Ruby in `.ruby-version`, and the exact gems in `GEMS` in
  [ci.yml](.github/workflows/ci.yml). Install each one with
  `gem install --ignore-dependencies <name> -v <version>`; a plain `gem install rubocop` brings in
  newer dependencies. The scripts stop if RuboCop, its parsers or a plugin has the wrong version. Scenarios
  about the project index or `--mcp` also need `FIXTURE_GEMS` from the same file; without them RuboCop
  records a different result. Set `RUBOCOP` if the right `rubocop` isn't the one on your `PATH`.

You don't need Ruby to build rbcop, but a few scenarios in `cargo test` fail without those gems.

## Fixing a difference

1. Read RuboCop's version of the cop. [docs/porting-cops.md](docs/porting-cops.md) explains how cops
   are written here, and which helpers exist. Many bugs come from code where Prism's tree and the
   parser gem's differ, because RuboCop's cops see the parser gem's.
2. Add a scenario: a directory in `tests/scenarios/` with `args` (such as `--only Style/For`) and a
   `project/` that holds a `.rubocop.yml`, a `Gemfile` and the Ruby files. Include cases that
   should *not* be reported.
3. Record it with `scripts/scenarios.sh <name>`. That writes `expected.txt` and `status` from
   RuboCop's output. Don't edit them by hand: CI records them again and fails if they change.
4. Check that `cargo test --release --test scenarios` fails without your fix and passes with it.

Autocorrection has its own cases in `tests/autocorrect/` (`tests/autocorrect/record.sh <name>`), and
formatters in `tests/formatters/` (`scripts/formatters.sh <name>`).

## Before you push

Run `scripts/ci.sh`: formatting, clippy, build and tests. CI runs the same on Linux, builds and tests
on Windows, checks the minimum Rust version and the dependencies for known vulnerabilities, and records the
fixtures again.

- On your first pull request CI waits until a maintainer approves the run.
- The larger comparison, on real projects such as rails and discourse, runs on the maintainer's
  machines. You aren't expected to run it.

Keep a pull request to one topic, and say in it which RuboCop behaviour it matches.
