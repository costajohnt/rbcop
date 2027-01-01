# rbcop

<p align="center"><img src="docs/rbcop.jpg" alt="rbcop logo: a rust-colored shield with a ruby" width="480"></p>

Drop-in replacement for RuboCop 1.93.0. Same config, same command line, same output, [2.3x to 20x faster](#speed) than `rubocop --parallel` in CI (17x to 20x when rbcop implements every enabled cop).

`gem "rbcop", require: false`, then `bundle exec rbcop`.

A reimplementation of [RuboCop](https://github.com/rubocop/rubocop) 1.93.0 in Rust, built on [Prism](https://github.com/ruby/prism) (`ruby-prism` crate).

The target is byte-identical output: same offenses, ranges, messages, `[Correctable]` flags, autocorrections, formatter output and exit status as RuboCop 1.93.0 for the same files and configuration. All 613 cops in RuboCop's `config/default.yml` are implemented. rubocop-performance, rubocop-rails, rubocop-minitest, rubocop-rspec, rubocop-rspec_rails, rubocop-factory_bot, rubocop-capybara, rubocop-thread_safety, rubocop-sorbet, rubocop-packaging, rubocop-rake, rubocop-graphql, rubocop-shopify, the standard family (standard-custom, standard-performance, standard-rails), rubocop-discourse and rubocop-i18n run natively ([docs/plugins.md](docs/plugins.md)). Other plugins (rubocop-require_tools and so on) and custom cops do not; rbcop hands them to RuboCop when one is installed, and otherwise says which cops it skips (see [Plugins and custom cops](#plugins-and-custom-cops)).

## Install

- Gemfile: `gem "rbcop", require: false`, then `bundle exec rbcop` where you ran `bundle exec rubocop`. The gem carries a prebuilt binary (macOS arm64/x86_64, Linux x86_64/aarch64 glibc and musl); no Rust toolchain is needed.
- GitHub Actions: `uses: costajohnt/rbcop@v<version>` downloads and caches the release binary, and keeps rbcop's result cache between runs ([inputs](docs/migration.md#github-actions)).
- Homebrew: `brew install costajohnt/tap/rbcop`. Release archives with each release.
- Cargo: `cargo install rbcop` builds it from source (Rust 1.95 or newer, a C compiler and libclang).
- In a Rust program: [As a library](#as-a-library).

The Linux glibc binaries (`*-linux-gnu` archives and gems) need glibc 2.17 or newer (CentOS 7, Ubuntu 14.04, Debian 8 and later); the musl ones are statically linked. Each release lists every file's SHA-256 in `SHA256SUMS` (also committed as `packaging/checksums/<version>.sha256`), and releases after 0.1.4 carry a GitHub build-provenance attestation for each file: `gh attestation verify rbcop-<version>-<target>.tar.gz -R costajohnt/rbcop` checks that it was built by this repository's release workflow. rbcop is 0.x: every published release is meant to be pinned, and from the release after 0.1.4 on, patch releases fix bugs only ([docs/releasing.md](docs/releasing.md#versions)).

[docs/migration.md](docs/migration.md) covers switching a project from RuboCop: Gemfile, binstubs, CI, editors and plugins. `docs/releasing.md` describes how releases are built.

## Build

```sh
cargo build --release   # needs Rust 1.95 or newer and libclang (e.g. libclang-dev), for bindgen
```

The binary is `target/release/rbcop`.

## As a library

A Rust program can lint and correct Ruby in its own process, without starting Ruby or rbcop:

```rust
use std::path::Path;

let config = rbcop::Config::from_file(Path::new("/app/.rubocop.yml"))?;
let report = rbcop::lint(source, Path::new("/app/a.rb"), &config);
for offense in &report.offenses {
    println!("{}: {}", offense.cop, offense.message);
}
```

To apply corrections yourself, ask for them and read the cop's mode:

```rust
let config = config.record_edits(true);
let report = rbcop::lint(source, Path::new("/app/a.rb"), &config);
for offense in &report.offenses {
    // `edits` are byte ranges of `report.text`: (start, end, replacement).
    let mode = config.autocorrect_mode(offense.cop); // Some(Mode::Safe) for -a, Some(Mode::All) for -A only
}
let catalog = rbcop::cops(); // every implemented cop, and whether it can correct
```

`report.warnings` holds what the command line prints as warnings for the file (a directive naming no department, a cop's own warning) and `report.errors` the failures; neither is an offense. The API is on [docs.rs](https://docs.rs/rbcop). Any release before 1.0 may change it, so pin an exact version (`rbcop = "=0.11.0"`). A build that has another version of Prism cannot link rbcop.

A program can also add its own cops, to these calls or to a command line of its own: see [docs/custom-cops.md](docs/custom-cops.md).

## Usage

The command line is RuboCop's. Options, `.rubocop.yml` lookup and inheritance, `RUBOCOP_OPTS`, `.rubocop` argument files, inline `# rubocop:disable` / `enable` / `todo` comments, output and exit status follow RuboCop 1.93.0.

```sh
rbcop [options] [paths...]
rbcop -a [paths...]    # safe autocorrect
rbcop -A [paths...]    # all autocorrections
rbcop -f json -o report.json
```

All builtin formatters are supported (`-f json` is documented, with the exit codes and a compatibility policy, in [docs/json-output.md](docs/json-output.md)), plus `-f rdjson` for reviewdog ([docs/migration.md](docs/migration.md#reviewdog)), as are the display options, `--fail-level`, `--stdin` (with `-a`/`-A` it prints the corrected source after the report), `-L`, `--show-cops`, `-v` and `-V`.

`--auto-gen-config` (with its options), `--regenerate-todo`, `--disable-uncorrectable` and `--report-unused-todo-entries` are supported. The server options are accepted and run in process (no server is started), `--lsp` runs RuboCop's language server, `--mcp` its MCP server, and `--changed` limits the run to files git reports as changed. Plugin and custom cops rbcop does not implement, `-r`/`--plugin` and custom formatter classes run with RuboCop when one is installed (see [Plugins and custom cops](#plugins-and-custom-cops)). ERB in config files is rendered by running `ruby`, as RuboCop renders it, and remote `inherit_from` URLs are fetched as RuboCop fetches them. The result cache (`--cache`, `--cache-root`, `AllCops: UseCache`) works as RuboCop's, in its own `rbcop_cache` directory. [docs/known-gaps.md](docs/known-gaps.md) lists these and every other known difference, including a few deliberate ones (for example, `-o` pointing at a file being inspected is refused). `-a`/`-A` do not write files that resolve (through symlinks) outside the working directory and the paths given on the command line; those are reported uncorrected with a warning.

## Plugins and custom cops

rbcop reads plugin configuration (`plugins:` and `require:` gems contribute their `config/default.yml`), and runs natively the cops it implements: RuboCop's own and those of the plugins in [docs/plugins.md](docs/plugins.md) (rubocop-performance, rubocop-rails, rubocop-minitest, rubocop-rspec, rubocop-rspec_rails, rubocop-factory_bot, rubocop-capybara, rubocop-thread_safety, rubocop-sorbet, rubocop-packaging, rubocop-rake, rubocop-graphql, standard-custom, standard-performance, standard-rails, rubocop-shopify, rubocop-discourse, rubocop-i18n). Cops it cannot run (other plugins such as rubocop-require_tools, custom cops from `require: ./lib/cops/my_cop.rb`) go to RuboCop: the fallback. To run a project's own cops without RuboCop, write them in Rust and build rbcop with them ([docs/custom-cops.md](docs/custom-cops.md)); [docs/porting-custom-cops.md](docs/porting-custom-cops.md) is the procedure for porting existing Ruby cops, with scripts that start the crate and prove the output identical.

The fallback is on by default and needs a RuboCop. rbcop uses `RBCOP_RUBOCOP` when set (for example `RBCOP_RUBOCOP="bin/rubocop"`), else `bundle exec rubocop` when the project's `Gemfile.lock` has the rubocop gem, else `rubocop` on `PATH`. It runs RuboCop once more for exactly the cops rbcop cannot run (`--except` every cop rbcop implements) with the same configuration and options, and merges its offenses into its own report, so formatters, `--fail-level` and the exit status see one run. RuboCop parses only the files one of those cops may inspect (enabled there, its `Include`/`Exclude`, or an enable directive). With the result cache on, each file's fallback offenses are cached too (keyed also on the RuboCop command, the contents of the Ruby files RuboCop has loaded and the cops' `external_dependency_checksum`, as RuboCop's own cache is), so on a warm run RuboCop skips the unchanged files (it still starts: it loads the required code, and prints what that prints, on every run). The saving is smaller than without the fallback, since RuboCop still parses the files it gets, but core cops no longer run in Ruby. A project that needs no fallback never starts RuboCop. If RuboCop fails to run (say `bundle exec` outside an installed bundle), rbcop exits 2 with its error.

RuboCop loads the project's Ruby (its Gemfile, plugins, cop files), as it would if you ran it, so rbcop says so first on stderr: `rbcop: running bundle exec rubocop for 1 cop it does not implement (Require: 1); set RBCOP_FALLBACK=0 to skip RuboCop` (stdout is unchanged; no line under `RBCOP_FALLBACK=1`, which asked for it). Under `--lsp`, `--mcp`, the server options, `--editor-mode` or `--stdin` (an editor opening a project), wherever they come from (command line, `.rubocop`, `RUBOCOP_OPTS`), the fallback and the hand-off run only with `RBCOP_FALLBACK=1`. `RBCOP_FALLBACK=0` (or `false`, `no`, `off`) turns it off: no Ruby is started for it at all. rbcop also runs `ruby` to render ERB in config files and to fetch remote `inherit_from` URLs, only when the config has them; [docs/known-gaps.md](docs/known-gaps.md) ("Security: when rbcop runs Ruby") lists every case and how to avoid each.

With no RuboCop found, or with `RBCOP_FALLBACK=0`, rbcop skips those cops and says so on stderr instead of skipping them silently:

```
rbcop: not running 1 cop it does not implement (Require: 1); set RBCOP_FALLBACK=1 to run them with RuboCop
rbcop: RuboCop runs them when one is found: add the rubocop gem to the bundle, put rubocop on PATH, or set RBCOP_RUBOCOP
```

(the second line only when none was found). Cops defined by Ruby code the config requires (`require: ./lib/cops/my_cop.rb`, or a plugin gem rbcop could not load) are named as "cops from Ruby code the config requires", since rbcop cannot know their names. A plugin that defines no cops but works through Ruby code (rubocop-erb's ERB extraction) is named as "the Ruby code of plugin rubocop-erb": rbcop runs no cops on the files its `AllCops: Include` brings in (the `.erb` views), and with the fallback RuboCop runs every cop on them. `RBCOP_FALLBACK=1` runs the fallback with `rubocop` even when none was found.

`-r`/`--require`, `--plugin` and custom formatter classes (`-r ./my_formatter.rb --format MyFormatter`) load Ruby code that can change anything, so rbcop hands the whole run to the same RuboCop with the same arguments: the output is RuboCop's, with no speedup. With no RuboCop found, or `RBCOP_FALLBACK=0`, rbcop refuses them (exit 2).

`--no-ruby` (or `RBCOP_NO_RUBY=1`), rbcop's own option, guarantees rbcop never starts `ruby`, `rubocop` or `bundle`, whatever `RBCOP_FALLBACK` says: for a pinned binary in an environment without Ruby. The cops the fallback would run are skipped and reported (on stderr, and as `skipped_cops` and `skipped_ruby_code` in `-f json`); anything else that needs Ruby (ERB in config files, remote `inherit_from`, `inherit_gem`, `AllCops/ProjectIndexIncludesGems`, `-r`, `--plugin`, custom formatter classes) fails with exit 2 and a `rbcop: --no-ruby: ...` error. [docs/known-gaps.md](docs/known-gaps.md) ("Security: when rbcop runs Ruby") has the details.

When the project's `Gemfile.lock` has another version of RuboCop, or of a plugin the configuration loads, than rbcop implements, rbcop names them in one line on stderr: `rbcop: the lockfile has rubocop-rspec 3.11.0 (rbcop implements 3.12.0): offenses can differ; set RBCOP_VERSION_NOTICE=0 to hide this`. stdout and the exit status are unchanged, and editors, servers and `--stdin` never get the line.

`rbcop --rbcop-version` prints the version of rbcop itself. `-v` and `-V` print what RuboCop's do.

Limits of the fallback:

- With `-a`/`-A`, RuboCop corrects its cops first, then rbcop corrects the result; the two never iterate together, so a correction that triggers the other side's cop is fixed on the next run. Each side locates its offenses, and a formatter that quotes source lines (the default one) quotes them, in the source that side saw: where both correct the same file, a position can differ from RuboCop's by what the other side's corrections moved (docs/known-gaps.md).
- `--diff` does not use the fallback (the RuboCop child corrects by writing files; with `RBCOP_FALLBACK=1` the combination is refused). `--stdin` uses it only with `RBCOP_FALLBACK=1` (above): the child reads the same source and, with `-a`/`-A`, corrects it before rbcop does. `--lsp` and `--mcp` also use it only with `RBCOP_FALLBACK=1`, and keep one RuboCop running for all requests.
- What a fallback cop prints itself (rubocop-require_tools' `Note: Could not load` lines) comes before rbcop's report instead of interleaved with RuboCop's.
- `Lint/RedundantCopDisableDirective` never reports a directive naming a plugin or custom cop rbcop does not implement (nor a `disable all` while one is loaded), with or without the fallback; RuboCop reports those that turn out redundant (docs/known-gaps.md).
- The `offenses` formatter does not mark plugin cops `[Safe Correctable]`, and `--display-only-safe-correctable` leaves them out.

## Parity

`scripts/oracle.sh` records RuboCop's offenses on a corpus with every cop enabled (`config/all-cops.yml`), and `scripts/check-cops.sh` compares rbcop with those recordings. On nine corpora every implemented cop matches with zero differences:

| Corpus | Offenses (RuboCop = rbcop) | Differences |
|---|---:|---:|
| specs (RuboCop's spec examples) | 78,210 | 0 |
| rails | 371,066 | 0 |
| discourse | 904,223 | 0 |
| rubocop-src | 34,217 | 0 |
| jekyll | 15,205 | 0 |
| chef | 170,322 | 0 |
| fastlane | 118,997 | 0 |
| brew | 257,246 | 0 |
| mastodon | 73,881 | 0 |

Counts are from the gate run on 2026-12-24 at commit 22b9e265 against RuboCop 1.93.0.

`scripts/check-cold.sh` covers cops that rarely fire on those corpora, using RuboCop's own spec examples with their config variants: 1,443 offenses, 0 differences, and `-A` output identical to a live `rubocop -A` run. `scripts/check-autocorrect.sh` and `scripts/check-autocorrect-all.sh` compare `-a`/`-A` output with RuboCop on corpus files. Files skipped by the gates are listed in `scripts/check-skip.txt`, `scripts/cold-skip.txt` and `scripts/autocorrect-skip.txt`, with the reasons in docs/known-gaps.md.

## Speed

CI-shaped runs (Linux container, 4 CPU cores, each project's own config, rbcop 0.9.0 and RuboCop 1.93.0 with an empty result cache, median of 3): rbcop is 17x to 20x faster than `rubocop --parallel` where it implements every enabled cop (rails, brew). Where the config enables cops rbcop does not implement, rbcop runs them with RuboCop (on by default, see [Plugins and custom cops](#plugins-and-custom-cops)), and that RuboCop child takes most of the time: 2.3x to 6.3x. With `RBCOP_FALLBACK=0` (those cops skipped) it is 15x to 18x there.

| Codebase | Files | `rubocop --parallel` | rbcop | Speedup | rbcop, `RBCOP_FALLBACK=0` | Speedup |
|---|---:|---:|---:|---:|---:|---:|
| rails | 3,476 | 28.4 s | 1.39 s | 20x | | |
| discourse | 12,441 | 79.7 s | 28.89 s | 2.8x | 4.72 s | 17x |
| mastodon | 3,297 | 40.6 s | 6.48 s | 6.3x | 2.74 s | 15x |
| brew | 1,977 | 42.7 s | 2.58 s | 17x | | |
| solidus | 2,171 | 17.4 s | 6.14 s | 2.8x | 1.00 s | 17x |
| fastlane | 1,355 | 18.1 s | 7.72 s | 2.3x | 1.02 s | 18x |

With a warm result cache (an unchanged tree) rbcop takes 0.2 to 1.4 s on these projects and RuboCop 1.5 to 3.9 s, except on discourse: there 0.9.0 takes 26 s and RuboCop 5.2 s, because rbcop's entries go over the cache's size limit (#1000, fixed in 0.10.0). Method, 2-core numbers and raw data: [docs/benchmarks.md](docs/benchmarks.md).

## Gates

```sh
scripts/ci.sh   # cargo fmt --check, clippy -D warnings, cargo build and cargo test (all --release --locked)
RBCOP_CORPUS=<corpus dir> RBCOP_ORACLE=<oracle dir> RUBOCOP=<rubocop 1.93.0> scripts/ci.sh
                # the above plus check-cops.sh all, check-cold.sh and check-plugins.sh
```

`cargo test` replays recorded RuboCop output: every cop's RuboCop spec examples with their config variants, offenses and `-A` results (`tests/spec_corpus`, recorded by `scripts/record-spec-corpus.sh`), config scenarios (`tests/scenarios`), formatter and CLI goldens (`tests/formatters`), `--show-cops` (`tests/show_cops`) and autocorrect cases (`tests/autocorrect`). The scripts that record them (`scripts/record-spec-corpus.sh`, `scripts/scenarios.sh`, `scripts/formatters.sh`, `scripts/show-cops.sh`, `tests/autocorrect/record.sh`) and the oracle, autocorrect and cold-corpus gates need RuboCop 1.93.0 as `$RUBOCOP` or on `PATH`. Each script's header documents its arguments and environment.

[docs/porting-cops.md](docs/porting-cops.md) describes how a cop is ported and checked, including how the corpora and oracles are laid out. [docs/rubocop-config-semantics.md](docs/rubocop-config-semantics.md) describes the configuration rules `src/config/` follows. [docs/upgrading-rubocop.md](docs/upgrading-rubocop.md) is the process for moving to a new RuboCop release.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) covers reporting a difference from RuboCop, recording fixtures and what CI runs.

## License and credits

rbcop is released under the MIT license (see `LICENSE`).

- [RuboCop](https://github.com/rubocop/rubocop) (MIT, Copyright (c) 2012-26 Bozhidar Batsov): rbcop's cop logic, messages and behaviour are ported from RuboCop's source, and `config/default.yml` and `config/obsoletion.yml` are RuboCop's files, compiled into the binary. RuboCop's license is in `config/LICENSE`.
- [Prism](https://github.com/ruby/prism) (MIT, Copyright 2022-present Shopify Inc.): the Ruby parser, through the `ruby-prism` crate. A patched copy lives in `vendor/ruby-prism` with its license in `vendor/ruby-prism/LICENSE.md`.
