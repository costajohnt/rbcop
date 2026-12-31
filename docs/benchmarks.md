# Benchmarks

How fast rbcop is against RuboCop 1.93.0 in the setting most users care about: a CI step, which
starts with no RuboCop result cache unless the workflow restores one.
Tracking issues: #388, #808.

## CI-shaped runs (Linux container)

The published rbcop 0.9.0 binary (x86_64-unknown-linux-gnu) against RuboCop 1.93.0, measured on
2026-12-31. Each corpus is linted with its own `.rubocop.yml` (brew: default config), pinned to 2 and
4 CPU cores, RuboCop with an empty result cache. Median of 3 runs, wall seconds. rbcop runs as users
get it: `RBCOP_FALLBACK` unset, so cops it does not implement run in a RuboCop child (README, "Plugins
and custom cops"). Raw rows: [benchmarks/ci.tsv](benchmarks/ci.tsv),
[benchmarks/boot.tsv](benchmarks/boot.tsv), [benchmarks/file.tsv](benchmarks/file.tsv).

| corpus | files | RuboCop, 1 process | RuboCop `--parallel`, 2 cores | rbcop, 2 cores | speedup, 2 cores | RuboCop `--parallel`, 4 cores | rbcop, 4 cores | speedup, 4 cores |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| rails | 3,476 | 100.6 | 53.4 | 2.43 | 22.0x | 28.4 | 1.39 | 20.4x |
| discourse | 12,441 | 280.7 | 148.9 | 52.88 | 2.8x | 79.7 | 28.89 | 2.8x |
| mastodon | 3,297 | 131.6 | 70.2 | 11.19 | 6.3x | 40.6 | 6.48 | 6.3x |
| brew (default config) | 1,977 | 146.5 | 79.5 | 4.43 | 17.9x | 42.7 | 2.58 | 16.6x |
| solidus | 2,171 | 58.3 | 31.8 | 10.62 | 3.0x | 17.4 | 6.14 | 2.8x |
| fastlane | 1,355 | 62.1 | 33.6 | 14.24 | 2.4x | 18.1 | 7.72 | 2.3x |

Speedup is RuboCop `--parallel` over rbcop on the same cores. Against single-process RuboCop, rbcop on
2 cores is 4.4x (fastlane) to 41x (rails) faster. Files are those `rubocop -L` lists.

On rails and brew rbcop implements every enabled cop and starts no RuboCop. discourse, mastodon,
solidus and fastlane enable cops rbcop does not implement (21 rubocop-discourse cops on discourse,
I18n/RailsI18n on mastodon, and on mastodon, solidus and fastlane the cops of the Ruby files their
configs `require:`), so rbcop starts RuboCop for them. That child parses every file one of those cops may
inspect, in RuboCop's parallel worker processes (#831), and it is most of rbcop's time there. The same
runs with `RBCOP_FALLBACK=0` (those cops skipped, with a notice on stderr):

| corpus | rbcop, 2 cores | `RBCOP_FALLBACK=0`, 2 cores | speedup, 2 cores | rbcop, 4 cores | `RBCOP_FALLBACK=0`, 4 cores | speedup, 4 cores |
|---|---:|---:|---:|---:|---:|---:|
| discourse | 52.88 | 7.76 | 19.2x | 28.89 | 4.72 | 16.9x |
| mastodon | 11.19 | 5.01 | 14.0x | 6.48 | 2.74 | 14.8x |
| solidus | 10.62 | 1.74 | 18.3x | 6.14 | 1.00 | 17.4x |
| fastlane | 14.24 | 1.82 | 18.5x | 7.72 | 1.02 | 17.7x |

The speedup columns here are RuboCop `--parallel` over rbcop with `RBCOP_FALLBACK=0`. On these
trees the skipped cops report no offenses, so the output is the same either way (see Method);
on another tree they may.

CPU time (user) per run on 2 cores: rails 104 s RuboCop `--parallel` vs 4.6 s rbcop, discourse 287 s
vs 99 s (14 s with `RBCOP_FALLBACK=0`), mastodon 137 s vs 20 s (9.6 s), brew 155 s vs 8.0 s, solidus
61 s vs 19 s (3.3 s), fastlane 64 s vs 26 s (3.4 s).

### Result cache

The same corpora on 4 cores with a result cache: rbcop without one (`--cache false`), with a fresh
`--cache-root` (cold), and both tools with the same root again on the unchanged tree (warm).

| corpus | rbcop, no cache | rbcop, cold | rbcop, warm | RuboCop, warm | user s: rbcop, no cache | rbcop, warm | RuboCop, warm |
|---|---:|---:|---:|---:|---:|---:|---:|
| rails | 1.39 | 1.60 | 0.22 | 1.71 | 4.9 | 0.2 | 2.5 |
| discourse | 28.89 | 30.69 | 26.33 | 5.16 | 104.3 | 89.9 | 6.6 |
| mastodon | 6.48 | 7.07 | 1.41 | 2.60 | 21.3 | 1.3 | 5.5 |
| brew (default config) | 2.58 | 2.62 | 0.45 | 3.91 | 8.2 | 0.5 | 6.9 |
| solidus | 6.14 | 6.36 | 1.30 | 1.98 | 20.2 | 1.5 | 3.7 |
| fastlane | 7.72 | 7.67 | 1.12 | 1.53 | 26.4 | 1.1 | 2.8 |

On five corpora a warm rbcop is faster than a warm RuboCop. On discourse 0.9.0 is not: with the
fallback on it keeps two entries per file, 24,882 here, which is over the default `MaxFilesInCache` of
20,000, so every run removes half of them and the next one inspects those files again. #1000 counts
the two as one.

### Start-up and one file

2 cores, median of 3:

| run | wall s |
|---|---:|
| `rubocop --version` | 0.60 |
| `bundle exec rubocop --version` (Gemfile with rubocop, -performance, -rails, -rspec) | 0.86 |
| `rbcop --version` | 0.03 |
| RuboCop on mastodon's `app/models/account.rb` (mastodon's config, 6 plugins), empty cache | 2.27 |
| rbcop on the same file | 1.02 |
| rbcop on the same file, `RBCOP_FALLBACK=0` | 0.18 |

### Method

- Machine: a Linux container (Debian 13.8, kernel 7.0.14-35-pve, x86_64) limited to 5 CPUs on an Intel
  Core i5-9500 host: 6 cores, no hyperthreading, turbo off, 3.0 GHz. Ruby 4.0.6 without YJIT enabled
  (its default), RuboCop 1.93.0 with Parser 3.3.12.0, Prism 1.9.0, rubocop-ast 1.54.0, rubocop-performance
  1.27.0, rubocop-rails 2.38.0, rubocop-rspec 3.11.0, rubocop-rspec_rails 2.34.0, rubocop-capybara 3.1.0,
  rubocop-factory_bot 2.28.0, rubocop-minitest 0.42.1, rubocop-i18n 3.3.0, rubocop-packaging 0.6.0, and
  for discourse rubocop-discourse 3.20.0 with rubocop-discourse-base 1.0.0. rbcop 0.9.0 implements
  these versions, except rubocop-minitest (it has 0.41.0) and rubocop-discourse (left to the fallback).
- RuboCop ran from a gem home with those gems, through a wrapper that sets `GEM_HOME`/`GEM_PATH` and
  runs `ruby .../bin/rubocop`. For discourse the wrapper activates Rack 2.2.24, the version its lockfile
  has: RSpecRails/HttpStatus reads the status names from the installed Rack, and Rack 3 renamed some.
  rbcop's fallback ran the same RuboCop (`RBCOP_RUBOCOP`). The `bundle exec` row used a Gemfile with
  rubocop, rubocop-performance, rubocop-rails and rubocop-rspec at the versions above.
- `scripts/bench-ci.sh` with `PROJECT_CONFIG=1` (brew without it) and `RBCOP` naming the published
  binary, 3 rounds. Each round runs every corpus and tool in turn, so slow drift spreads over all rows.
  2 cores are CPUs 1,3 and 4 cores are 0,1,3,4. Single-process RuboCop ran on the 2-core set only; it
  uses one thread.
- RuboCop `--parallel` got a fresh `--cache-root` per run, then a second run on the same root (warm);
  single-process RuboCop ran with `--cache false`. The `rbcop` rows ran with `--cache false`; the
  RuboCop child then still inspects in parallel, with a cold result cache in a directory of its own. The
  corpus files were in the OS page cache for every run.
- Corpora: rails 48dc419, discourse 7d3d93e0, mastodon 9e3fab2, fastlane 511c072, solidus, and brew's
  `Library/Homebrew`, whose config inherits `../.rubocop.yml`, which the corpus does not have, so it ran
  with `--force-default-config`. Three configs were edited so that RuboCop loads them: rails without
  rubocop-md (not installed; rbcop does not lint Markdown) and its `Markdown:` section; fastlane without
  rubocop-require_tools (not installed) and its `Require/MissingRequireStatement` section; solidus without
  `storefront/.rubocop.yml`, which RuboCop rejects (`Metrics/LineLength` moved to `Layout/LineLength`).
- Output was compared before timing, on the same machine: each corpus linted by RuboCop, by rbcop and
  by rbcop with `RBCOP_FALLBACK=0`, with the same config (`--format emacs`). Output and exit status
  were identical in all three (offenses: rails 1, discourse 0, mastodon 17, brew 113,506, solidus 4,172,
  fastlane 0), and every timed run's exit status matches between the tools.
- Load: a run started only after the container had been quiet for 5 seconds, and would have been redone
  if other processes in it had used more than 0.3 CPUs meanwhile. The contaminated column is 0 in all
  240 rows. The host's other containers stayed on: they used at most 1.4 CPUs on average during any run
  over 5 seconds.
- Spread: the 3 runs of a row are mostly within 5% of each other. The exceptions are single slower
  runs, which the median leaves out: at most 20% above the median for runs over 5 s (rbcop on fastlane
  with 2 cores, 17.15 s against 14.24 s), and more for some runs of a few seconds; see the TSVs.

### Caveats

- This is not a GitHub runner. Hosted runners use server CPUs whose vCPUs are usually hyperthreads, two
  to a physical core; here each CPU is a whole core. Absolute times will differ, and the ratios may.
- The table this replaces (rbcop e2804db7 and 1a576635 against RuboCop 1.92.2, 2.4x to 25x at 4 vCPUs) is
  in git history. It was measured on another machine with hyperthreads, so comparing
  the two tables says nothing about a change in rbcop's speed.
- Only lint time is measured: not checkout, Ruby setup or `bundle install`, which a CI job pays
  for RuboCop and its plugins and which the rbcop binary (action or gem) does not need unless
  the fallback runs.

## Where rbcop's time went (#388)

Profiles of rbcop at 64da3c3 (macOS `sample`, release build with line tables), linting discourse
(12,609 files) and rails (3,467 files), with the default config and with every cop (`--only` all).
Shares are of the samples inside the per-file `runner::analyze`.

| hot spot | where | fixed in |
|---|---|---|
| `--only`/`--except` cop selection scanned the 612-name list for each cop of each file | `main.rs` `match_name` | #394 |
| regexps compiled per file or node from config (AllowedPatterns, CommentAnnotation keywords) | `ruby_regex`, `annotation_comment::regex` | #395 |
| `Config#for_cop` scanned ~700 keys twice and cloned two maps per call; SipHash on cop names; glob matching allocated per pattern and path; getcwd per file | `config/mod.rs`, `config/glob.rs` | #398 |
| Lint/DuplicateMethods#humanize_scope: O(n^2) `format!` per `def` (18% of rails samples) | `lint/duplicate_methods.rs` | #400 |
| fixed file chunks per worker: the busiest of 10 workers ran 3.4x longer than the idlest | `main.rs` | #399 |
| variable_force's tree built by 9 cops, token translation by 12, every file parsed 3 times | `source.rs`, `helpers/` | #401 |
| per-node allocation in Lint/Debugger, Naming identifier lists, DuplicateMethods ancestors | cops | #403 |
| no cross-crate inlining | `Cargo.toml` | #404 |

Top cops by samples at 64da3c3, discourse (share of `analyze`):

| default config | | all cops | |
|---|---:|---|---:|
| Lint/DuplicateMethods | 6.9% | Layout/RedundantLineBreak | 15.8% |
| Lint/Debugger | 3.9% | Lint/DuplicateMethods | 3.5% |
| Layout/ExtraSpacing | 3.4% | Lint/Debugger | 2.0% |
| Style/NonNilCheck | 3.0% | Layout/ExtraSpacing | 1.8% |
| Style/CommentAnnotation | 2.9% | Style/NonNilCheck | 1.6% |
| Style/WordArray | 2.7% | Style/CommentAnnotation | 1.5% |
| Naming/HeredocDelimiterNaming | 2.3% | Style/WordArray | 1.4% |
| Layout/IndentationWidth | 2.2% | Layout/IndentationWidth | 1.2% |
| Lint/UnreachableLoop | 1.8% | Naming/HeredocDelimiterNaming | 1.2% |
| Lint/ShadowedArgument | 1.8% | Style/Copyright | 0.9% |

(Cops that share per-file work, such as the variable_force cops, are charged for it when they
run first.)

### Instructions per run, before and after

Load on a shared machine skews wall time but not the instructions a run retires, so each PR was
measured by instructions (macOS `/usr/bin/time -l`) on an M4 MacBook Air, alternating builds, median
of 3. Each PR alone against master (64da3c3):

| PR | rails, default | rails, all cops | discourse, default |
|---|---:|---:|---:|
| master | 234.6G | 440.6G | 600.0G |
| #394 `--only` sets | -0.1% | -47.3% | +0.1% |
| #395 regexp cache | -13.4% | -8.2% | -9.6% |
| #398 config lookups | -30.7% | -5.4% | -40.6% |
| #400 DuplicateMethods | -20.2% | -10.3% | -6.5% |
| #399 scheduling | 0% (wall -17%) | 0% (wall -13%) | 0% (wall -25%) |
| #401 shared analyses | -5.7% | -3.3% | -6.5% |
| #403 cop allocations | -2.8% | -0.6% | -3.9% |
| #394-#403 merged | -73.6% | -78.9% | -69.2% |
| ... plus #404 thin LTO | **-75.5%** | **-80.4%** | **-71.5%** |

Wall time on that (10-core, shared) machine for the last row: rails default 4.74 s to 1.25 s,
rails all cops 7.47 s to 1.89 s, discourse default 11.53 s to 3.55 s.

The standalone savings roughly add up to the merged build's; none of the PRs overlap.

What is left after them (discourse, default config): 70% of the time is the cops themselves,
spread thin (the top cop is 9%); parsing is 7%, Prism's separate lex pass for tokens another 4%.
Further large gains need method-name dispatch (calling a cop only for the call names it handles,
like RuboCop's `RESTRICT_ON_SEND`), which changes the cop trait. Layout/RedundantLineBreak (off
by default) reparses and re-serializes the enclosing scope per offense and dominates all-cops runs.

### Second round: each corpus with its own config

Profiled in a Linux container on an Intel Core i9-8950HK (no `perf` in the container, so an in-process
sampler, pprof-rs, in a scratch build), rbcop at 64b4a66f linting rails, discourse and mastodon
with their own `.rubocop.yml`. With a project config, choosing each file's cops cost more than
any cop: every one of the ~800 cops matched its Include/Exclude globs against the file, though
most share their department's lists. Shares of the profile samples, before and after:

| hot spot | rails | discourse | mastodon |
|---|---:|---:|---:|
| glob miss falling through to the hidden-file test (`hidden_file_in_not_hidden_dir`) | 5.4% to 0.4% | 9.9% to 1.7% | 6.9% to 0.7% |
| `Resolved::relevant` per cop (now a per-file memo over shared lists) | 8.9% to 1.0% | 12.0% to 5.5% | 16.1% to 2.4% |
| per-file scan of every cop's config and plugin, `disabled_names` per file | 12.3% to 0.7% | 7.8% to 0.6% | 4.1% to 0.4% |
| VariableForce's `lvasgn` keys built for files without a loop | 6.2% to 0.9% | 5.1% to 0.4% | 0.4% to 0.1% |
| depth guard walking the tree up to four times | 1.8% to 0.6% | 1.5% to 0.7% | 0.5% to 0.2% |
| `Source::comment_on_line` scanning every comment | 1.3% to 0.03% | 0.06% to 0% | 0.06% to 0% |
| fancy-regex compiling an unused anchored copy (RSpec/SpecFilePathFormat, per file) | | | 2.9 to 2.0 per parse sample |

Each corpus with its own config, all 10 CPUs of the container, `--cache false --format
quiet`, master 64b4a66f against the branch (release builds), alternating, median of 3. Load
average before the runs 4.1 to 8.1, mostly the previous run decaying; two single-threaded
RuboCop processes of another job ran throughout. Output was identical (`--format emacs` and
exit status, also on jekyll), and the gates below are unchanged.

| corpus | wall s, before | wall s, after | user s, before | user s, after |
|---|---:|---:|---:|---:|
| rails | 1.66 | 1.40 | 9.46 | 7.37 |
| discourse | 5.59 | 4.25 | 34.2 | 23.9 |
| mastodon | 3.08 | 2.54 | 21.6 | 18.0 |

What is left: on discourse `relevant` still takes about 5% (a list no other cop of the config
has is matched once per file and cop); the rest is the cops and their shared
analyses (token translation, charged to Style/Semicolon or Layout/ExtraSpacing as the first to
ask; VariableForce, charged to Lint/ShadowedArgument or Lint/UselessAssignment), parsing, and
the walker's dispatch.

## Hashers, allocator and release profile (#781)

The same i9-8950HK container, shared with other jobs (host load average 4 to 10), mastodon
with its own config, `--cache false`, pinned to 4 CPUs (`taskset -c 2-5`; unpinned runs of one
build varied 3x in CPU time). Builds interleaved in alternating order, 20 rounds; user+sys CPU
seconds, min (p25 within 0.3 points of it). Output identical in every run.

| change | CPU s, before | CPU s, after | change |
|---|---:|---:|---:|
| integer keys hashed with one multiply (`config::Fnv`), no double hash in `Fixes.seen` | 11.09 | 11.01 | -0.7% |
| Layout/ExtraSpacing slices a line's tokens (no by-line map), with the rest applied | 10.03 | 10.01 | -0.2% |
| mimalloc on glibc (it was musl only) | 10.91 | 9.99 | -8.4% |
| fat LTO instead of thin (release archives only) | 10.06 | 9.64 | -4.2% |

`--profile` per cop (min of 8 runs): the hashers took Lint/UselessAssignment (VariableForce) from
39.5 to 32.6 ms and Layout/IndentationWidth from 133 to 129 ms; the line slices took
Layout/ExtraSpacing from 442 to 406 ms (-8%).
One file (mastodon's `app/models/account.rb`, unpinned, 30 rounds): mimalloc 0.16 to 0.14 s.
Warm result cache (mastodon, 4 CPUs, 20 rounds), all four changes but fat LTO: 0.33 to 0.31 s.

Release profile, release build of rbcop alone (deps built) on the same box: thin LTO 166 s, thin
with `codegen-units = 1` 706 s and no faster at run time, fat LTO 262 s, fat with
`codegen-units = 1` 411 s and no faster than fat. The x86_64 glibc 2.17 archive built by
`scripts/dist/build.sh` with fat LTO and mimalloc still needs nothing newer than GLIBC_2.17. So `Cargo.toml` keeps thin LTO for gates and
local builds, and `scripts/dist/build.sh` builds the archives with fat LTO. `panic` stays
`unwind`: cop errors unwind to the callback's guard. PGO was not tried.

## Reproducing

CI-shaped runs (Linux, needs `taskset` and RuboCop 1.93.0 with the plugins the corpus loads;
`RUBOCOP` names it, `RBCOP_RUBOCOP` the one rbcop's fallback runs):

    PROJECT_CONFIG=1 scripts/bench-ci.sh ci.tsv 3 rubocop-par,rbcop,rbcop-nofallback,rbcop-cache,rubocop-single <corpus dir>...
    scripts/bench-ci.sh boot.tsv 3 boot <dir with a Gemfile that has rubocop>
    PROJECT_CONFIG=1 FILE=app/models/account.rb scripts/bench-ci.sh file.tsv 3 file <mastodon>

It times each tool pinned to CPUs (`CPUS_2`, `CPUS_4` override the lists; `RBCOP` names a prebuilt
binary), with a fresh RuboCop cache root per run. It waits for a quiet machine and redoes a run when
a CI gate or other work ran meanwhile. `rbcop` runs
with `RBCOP_FALLBACK` unset, `rbcop-nofallback` with `RBCOP_FALLBACK=0`. Without
`PROJECT_CONFIG=1` both tools run with `--force-default-config`. Rows are rep, corpus, CPUs,
tool, wall, user, sys, exit status, load average, contaminated, start time (epoch seconds).

Per-PR comparisons used `/usr/bin/time -l` on macOS (instructions retired, cycles elapsed) with
the builds run round-robin, default config (`--force-default-config`) and all cops
(`--only` with every cop `--show-cops` lists except Lint/RedundantCopDisableDirective).
