# Switching from RuboCop

rbcop is RuboCop 1.93.0's command line reimplemented in Rust. It reads the same `.rubocop.yml`, takes the same options and prints the same offenses, so switching is mostly a matter of installing it and calling `rbcop` where you called `rubocop`. This guide covers the Gemfile, `bundle exec`, CI and editors.

Before switching, check two things:

- **Plugins and custom cops.** rbcop runs RuboCop's 613 core cops and the plugins listed in [plugins.md](plugins.md) (rubocop-performance, rubocop-rails, rubocop-minitest, rubocop-rspec, rubocop-rspec_rails, rubocop-factory_bot, rubocop-capybara, rubocop-thread_safety, rubocop-sorbet, rubocop-packaging, rubocop-rake, rubocop-graphql, standard-custom, standard-performance, standard-rails, rubocop-shopify, rubocop-discourse). Cops from other plugins and custom cops loaded with `require:` are not run natively: rbcop runs them with RuboCop when the bundle has the rubocop gem (or `rubocop` is on `PATH`), and otherwise names them on stderr (see [Plugins and custom cops](#plugins-and-custom-cops) below). A project that uses only core cops needs nothing else and never starts RuboCop.
- **Options.** Every RuboCop 1.93.0 option is accepted (the `--server` options run in process); [known-gaps.md](known-gaps.md) lists every known difference.

## Gemfile

Add rbcop next to (or instead of) rubocop:

```ruby
group :development do
  gem "rbcop", require: false
end
```

and run `bundle install`. The gem ships a prebuilt binary, so no Rust toolchain is needed. There are gems for x86_64 and arm64 macOS and for x86_64 and aarch64 Linux (glibc and musl), plus a `ruby` platform gem carrying all of those binaries for lockfiles that list only `PLATFORMS ruby`. There is no Windows gem: on Windows, use the `x86_64-pc-windows-msvc.zip` archive of a release that has one.

If you replace the `gem "rubocop"` line in place, Bundler/OrderedGems may flag it: `rbcop` sorts before `rdoc` and `rspec`, where `rubocop` sorts after them. Move the line into alphabetical order (or run `bundle exec rbcop -a Gemfile`).

Keep `gem "rubocop"` and the plugin gems if the project uses plugin or custom cops rbcop does not implement (the fallback runs them with the bundle's RuboCop), if other tools load RuboCop as a library (haml-lint, erb_lint, ruby-lsp's RuboCop add-on, standard), or simply to compare the two. Remove it if nothing else needs it.

## bundle exec

The executable is `rbcop`, with RuboCop's options:

```sh
bundle exec rbcop              # was: bundle exec rubocop
bundle exec rbcop -a app lib
bundle exec rbcop --format github
```

The gem deliberately does not install a `rubocop` executable. Most projects that use plugins keep the rubocop gem in the bundle (every plugin depends on it), and two gems installing the same executable name means whichever was installed last wins: `bundle exec rubocop` would silently switch between the two. Calling `rbcop` keeps the choice explicit.

If scripts call a binstub, change its last line. Rails' generated `bin/rubocop`:

```ruby
#!/usr/bin/env ruby
require "rubygems"
require "bundler/setup"

# explicit rubocop config increases performance slightly while avoiding config confusion.
ARGV.unshift("--config", File.expand_path("../.rubocop.yml", __dir__))

load Gem.bin_path("rbcop", "rbcop")   # was: load Gem.bin_path("rubocop", "rubocop")
```

`bin/rubocop` then runs rbcop, and every script and CI step that calls `bin/rubocop` keeps working.

A Rake task built on `RuboCop::RakeTask` needs RuboCop's Ruby API; replace it with a task that shells out:

```ruby
desc "Run rbcop"
task :rubocop do
  sh "bundle exec rbcop"
end
```

## Without Bundler

- Homebrew: `brew install costajohnt/tap/rbcop`.
- Release archives: `rbcop-<version>-<target>.tar.gz`, for `aarch64-apple-darwin`, `x86_64-apple-darwin`, `{x86_64,aarch64}-unknown-linux-gnu` (glibc 2.17 or newer) and `{x86_64,aarch64}-unknown-linux-musl` (static). `scripts/dist/install.sh VERSION DIR` downloads the right one, checks it against the SHA-256 pinned in the repository (`packaging/checksums/VERSION.sha256`) and installs `DIR/rbcop`; it refuses an archive that is not listed or does not match.
- From source: `cargo build --release` (Rust 1.95 or newer).

## CI

rbcop keeps a result cache as RuboCop does (`AllCops: UseCache`, `--cache`, `--cache-root`, `RUBOCOP_CACHE_ROOT`), in `rbcop_cache` next to RuboCop's `rubocop_cache`. On a cold CI runner the cache is empty and every file is inspected, using all cores; a workflow that restores the cache directory between runs skips the unchanged files (the GitHub Action below does, see its `cache` input).

### GitHub Actions

The action downloads the release archive (cached across runs), checks it against the checksum pinned in the action's own ref on every run, and runs rbcop. A drop-in workflow for a project with core cops only:

```yaml
name: Lint
on: [push, pull_request]
jobs:
  rbcop:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: costajohnt/rbcop@v0.10.0
```

By default it runs `rbcop --format github --format progress`: offenses become annotations on the pull request, and the log keeps the usual progress output. Inputs:

| Input | Default | |
|---|---|---|
| `args` | `--format github --format progress` | rbcop's arguments; empty only installs `rbcop` on `PATH` |
| `version` | the action's version | the rbcop release to run |
| `fallback` | `auto` | run plugin and custom cops with RuboCop: `auto` when one is found, `true` always (`RBCOP_FALLBACK=1`), `false` never (`RBCOP_FALLBACK=0`). `auto` runs RuboCop, and so the repository's Ruby code, when the config needs it. `false` skips RuboCop only: rbcop still runs `ruby` for ERB in config files, remote `inherit_from` URLs and `AllCops/ProjectIndexIncludesGems` ([known-gaps.md](known-gaps.md#security-when-rbcop-runs-ruby)). |
| `cache` | `true` | keep the result cache between runs with `actions/cache` (keyed on the rbcop version, runner OS and architecture, the `.rubocop*.yml` and `Gemfile.lock` contents and the commit, restored from the newest entry with the same config), so files unchanged since then are not inspected again. Only `rbcop_cache` is kept, never `rubocop_cache` (remote `inherit_from` downloads, the fallback RuboCop's cache), and it is saved only from `push`, `pull_request`, `merge_group`, `schedule` and `workflow_dispatch` runs. It sets `RUBOCOP_CACHE_ROOT`, which overrides `--cache-root` and `AllCops: CacheRootDirectory`; `MaxFilesInCache` still prunes it. A run with offenses saves too. `false` leaves the cache settings alone. |
| `no-ruby` | `false` | `true` sets `RBCOP_NO_RUBY=1`: rbcop starts no `ruby`, `rubocop` or `bundle`, skipping and reporting the cops the fallback would run and failing (exit 2) on anything else that needs Ruby ([known-gaps.md](known-gaps.md#security-when-rbcop-runs-ruby)); wins over `fallback` |
| `rubocop` | (found) | the RuboCop command the fallback runs (`RBCOP_RUBOCOP`); by default `bundle exec rubocop` when `Gemfile.lock` has rubocop, else `rubocop` on `PATH` |

With plugins, install the bundle first so the fallback finds RuboCop:

```yaml
      - uses: actions/checkout@v4
      - uses: ruby/setup-ruby@v1
        with:
          bundler-cache: true
      - uses: costajohnt/rbcop@v0.10.0
```

If the project already runs `bundle exec rubocop` in a Ruby job, swapping that step for `bundle exec rbcop` (with the gem in the Gemfile) works as well.

### reviewdog

[reviewdog/action-rubocop](https://github.com/reviewdog/action-rubocop) loads its `RdjsonFormatter` with `--require`, which hands the whole run to RuboCop. `rbcop -f rdjson` prints the same Reviewdog Diagnostic Format itself (diagnostics with the cop name as code, and the correction as a suggestion), so pipe it to reviewdog instead:

```yaml
      - uses: actions/checkout@v4
      - uses: reviewdog/action-setup@v1
      - uses: costajohnt/rbcop@v0.10.0
        with:
          args: ''
      - env:
          REVIEWDOG_GITHUB_API_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: rbcop -f rdjson --fail-level error | reviewdog -f=rdjson -name=rubocop -reporter=github-pr-review
```

The output matches the formatter's (action-rubocop at 3ed4a94, `scripts/rdjson_formatter.rb`) on a run without RuboCop's result cache. Two differences: RuboCop does not cache the correction the formatter's suggestions come from, so its files served from the cache carry no `suggestions`, where rbcop's always do; and `--fail-level A`, which the formatter rejects, counts as `refactor` for the top-level `severity`. Unlike the formatter, which prints to stdout, `-f rdjson` honours `-o`.

### Other CI systems

Use the gem through Bundler (`bundle exec rbcop`), or `scripts/dist/install.sh` to fetch a binary.

## Plugins and custom cops

When the configuration enables cops rbcop cannot run (a plugin it does not implement, custom cops from `require: ./lib/cops/foo.rb`), rbcop runs RuboCop once more for exactly those cops (`--except` every cop rbcop implements), on the same files with the same configuration and options, and merges its offenses into its report: one report, one exit status. That RuboCop is `RBCOP_RUBOCOP` when set, else `bundle exec rubocop` when `Gemfile.lock` has the rubocop gem, else `rubocop` on `PATH`. So keep `gem "rubocop"` and the plugin gems in the Gemfile. The run is slower than core cops alone, since RuboCop still parses every file, but the core cops no longer run in Ruby. A project that needs none of this never starts RuboCop. Custom cops can also be written in Rust and linked into a build of rbcop, which then runs them itself: [custom-cops.md](custom-cops.md).

`-r`/`--require`, `--plugin` and custom formatter classes (`--format MyFormatter`) hand the whole run to that RuboCop, with the same arguments, so their output is RuboCop's.

With no RuboCop found, or with `RBCOP_FALLBACK=0`, rbcop skips those cops and prints on stderr, for example:

```
rbcop: not running 6 cops it does not implement (I18n/GetText: 4, I18n/RailsI18n: 2) or cops from Ruby code the config requires; set RBCOP_FALLBACK=1 to run them with RuboCop
rbcop: RuboCop runs them when one is found: add the rubocop gem to the bundle, put rubocop on PATH, or set RBCOP_RUBOCOP
```

(the second line only when none was found), and refuses `-r`, `--plugin` and custom formatter classes. With `--no-ruby` (or `RBCOP_NO_RUBY=1`) rbcop never starts Ruby at all: the same cops are skipped and reported (also in `-f json`, [json-output.md](json-output.md)), and a config that needs Ruby otherwise (ERB, remote `inherit_from`, `inherit_gem`) fails with exit 2. Cops from Ruby files the config requires are named as "cops from Ruby code the config requires", since rbcop cannot know their names. The README lists the fallback's limits.

## Editors

- Editors that run the `rubocop` executable with `--stdin` (Vim/ALE, Neovim's nvim-lint, Sublime Text's SublimeLinter-rubocop, Emacs flycheck) work with rbcop: point their executable setting at `rbcop` (or `bundle exec rbcop`, or `bin/rubocop` once the binstub runs rbcop). `--stdin` with `-a`/`-A` prints the corrected source as RuboCop does.
- Editors that start `rubocop --lsp` (vscode-rubocop, Neovim's built-in LSP client, Helix, Zed, Eglot) can start `rbcop --lsp` instead: diagnostics, formatting, quick fixes and the `rubocop.formatAutocorrects` commands answer as RuboCop's server does. Plugin and custom cops rbcop does not implement run there only with `RBCOP_FALLBACK=1` in the server's environment: opening a project does not run its Ruby unasked. ruby-lsp's RuboCop add-on loads RuboCop as a library, so it needs RuboCop.

## Switching back

Change `rbcop` back to `rubocop` in the places above. rbcop never writes configuration and reads RuboCop's files as they are.
