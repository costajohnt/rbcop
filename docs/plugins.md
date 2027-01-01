# Plugins

rbcop implements some RuboCop plugin gems natively. A project that lists one under `plugins:` (or
the older `require:`) gets that plugin's cops, with the same offenses and `-a`/`-A` output as RuboCop
running the pinned plugin version below.

| Gem | Version | Departments | Cops ported | Issue |
|---|---|---|---|---|
| rubocop-performance | 1.27.0 | Performance | all 52 | #283 |
| rubocop-rails | 2.38.0 | Rails | all 138 | #284 |
| rubocop-minitest | 0.42.1 | Minitest | all 56 | #286, #987 |
| rubocop-rspec | 3.12.0 | RSpec | all 116 | #285, #996 |
| rubocop-rspec_rails | 2.34.0 | RSpecRails | all 11 | #285 |
| rubocop-factory_bot | 2.28.0 | FactoryBot | all 11 | #285 |
| rubocop-capybara | 3.1.0 | Capybara, Capybara/RSpec | all 25 | #285, #673 |
| rubocop-thread_safety | 0.8.0 | ThreadSafety | all 10 | #755 |
| rubocop-sorbet | 0.17.2 | Sorbet | 63 of 63 (docs/sorbet-port-status.md) | #760 |
| rubocop-packaging | 0.6.0 | Packaging | all 4 | |
| rubocop-rake | 0.7.1 | Rake | all 5 | |
| rubocop-graphql | 1.9.0 | GraphQL | all 32 (docs/graphql-port-status.md) | #838 |
| standard-custom | 1.0.2 | Standard | all 1 | #1014 |
| standard-performance | 1.9.0 | none: configures rubocop-performance's cops | no cops of its own | #1014 |
| standard-rails | 1.6.0 | none: configures rubocop-rails' cops | no cops of its own | #1014 |
| rubocop-shopify | 3.1.0 | Lint, Style (RuboCop's own) | all 2 | #1015 |
| rubocop-discourse | 4.6.0 | Discourse, Discourse/Plugins, Discourse/Services | all 31 (docs/discourse-port-status.md) | |
| rubocop-i18n | 3.3.0 | I18n/GetText, I18n/RailsI18n | all 6 | #1002 |

Each version is the newest release that supports RuboCop 1.93.0 (rubocop-performance 1.27.0
requires `rubocop >= 1.89.0, < 2.0`, released 2026-08-16; rubocop-rails 2.38.0 requires
`rubocop >= 1.89.0, < 2.0`, released 2026-09-20;
rubocop-minitest 0.42.1 requires `rubocop >= 1.89.0, < 2.0`, released 2026-12-30;
rubocop-rspec 3.12.0 requires `rubocop ~> 1.92`, released 2026-12-31; rubocop-rspec_rails 2.34.0 requires
`rubocop ~> 1.89` and `rubocop-rspec ~> 3.5`, released 2026-12-22; rubocop-factory_bot 2.28.0
requires `rubocop ~> 1.72, >= 1.72.1`; rubocop-capybara 3.1.0 requires `rubocop ~> 1.89`, released
2026-10-16; rubocop-thread_safety 0.8.0 requires `rubocop ~> 1.89`, released 2026-09-14;
rubocop-sorbet 0.17.2 declares no rubocop dependency and refuses to load below `rubocop >= 1.75.2`,
released 2026-10-20; it needs rbi, rbs and spoom, so the oracle host and GitHub CI install those
too, at the versions in .github/workflows/ci.yml; rubocop-packaging 0.6.0 requires `rubocop >= 1.72.1, < 2.0`, released 2025-03-23;
rubocop-rake 0.7.1 requires `rubocop >= 1.72.1`, released 2025-02-16; rubocop-graphql 1.9.0
requires `rubocop >= 1.89, < 2`, released 2026-11-07; standard-custom 1.0.2 requires
`rubocop ~> 1.50`; standard-performance 1.9.0 and standard-rails 1.6.0 declare no rubocop
dependency but pin the plugin they configure, see "The standard family" below; rubocop-shopify
3.1.0 requires `rubocop ~> 1.89`; rubocop-discourse 4.6.0 requires `rubocop >= 1.82.0`, released
2026-12-24; rubocop-i18n 3.3.0 requires `rubocop >= 1.72.1`, released 2026-04-10). The gem's
`config/default.yml` is vendored as `config/plugins/<gem>.yml` (MIT, rubocop-i18n Apache-2.0;
`config/plugins/LICENSE-<gem>`), so the gem need not be
installed; a different installed version is ignored. When the project's lockfile has a newer release
of one (or of RuboCop), the config may name cops rbcop does not know yet: rbcop says so on stderr
(`Warning: rbcop: the lockfile has rubocop-minitest 0.43.0, rbcop implements 0.42.1: it does not know ...`) and leaves
the ones the config does not disable to RuboCop, as it does custom cops. For any other difference
between the locked version and rbcop's, older or newer, it prints one line that offenses can differ
(README, "Plugins and custom cops"); `RBCOP_VERSION_NOTICE=0` hides it.

## How it works

- `src/helpers/cop_registry.rs` `NATIVE_PLUGINS` lists each native plugin: gem name, departments and
  vendored default.yml.
- When a config's `plugins:` / `require:` names one, `Store::integrate_plugins` registers its cops
  (`register_plugin`) and merges its default.yml as RuboCop's ConfigurationIntegrator does.
- Its cops are ordinary cops in `src/cops/<department>/` (same `Cop` trait, dispatch and helpers).
  `--show-cops`, `--only`/`--except` and the junit formatter skip a native plugin's cops until it is
  loaded (`cop_registry::is_registered`), as RuboCop's registry only holds them then. The runner
  goes by each config's team (`Resolved::team_has`): Runner caches a config's cops when its first
  file is inspected, so a plugin that only a later config loads (`plugins:` in a subdirectory's
  `.rubocop.yml`) adds no cops to the configs whose files came before. A config mobilized after it
  runs only the plugin cops it has an entry for (`Resolved::missing_default_config_for`, RuboCop
  1.93.0), and the junit formatter lists only those.
- `REGISTRY` (directives, the validator, `--only`, `--list-enabled-cops-for`, `--show-docs-url`)
  holds RuboCop's cops, then each loaded plugin's. Plugins rbcop does not implement still add the
  cop classes their gem's `lib/` defines (`register_foreign`, `ruby_cops` in `src/config/mod.rs`),
  so directives naming them are not "unknown" and `--show-cops` lists them; since rbcop
  cannot run those cops (nor custom cops from a `require:`d Ruby file), a directive naming one is
  never reported as redundant, and neither is a `disable all` while such cops are loaded.
- `--only` names are qualified once configs have loaded (plugins add departments and cop names);
  `Store::set_only` then re-resolves the configs already loaded.
- Autocorrect order and `autocorrect_incompatible_with` come from `src/autocorrect/registry.tsv`
  (`scripts/autocorrect_registry.rb` requires each native plugin): RuboCop's cops, then each native
  plugin's in the order the plugins were loaded (`plugins:` order), as the registry (and the junit
  formatter's testcases) list them.

## rubocop-rails specifics

- `TargetRailsVersion` comes from `AllCops: TargetRailsVersion`, else the `railties` version in the
  `Gemfile.lock` / `gems.locked` found upward from the config's directory (as Bundler resolves it,
  so a lockfile with a `PATH` section and no Gemfile reachable from the working directory is
  ignored), else 5.0. Cops with a minimum Rails version are skipped below it.
- `Include`/`Exclude` defaults and per-cop settings come from the vendored default.yml; obsolete
  parameters come from `config/plugins/rubocop-rails-obsoletion.yml`.
- Inflection (`pluralize`, `singularize`, `underscore`, `camelize`, `tableize`) follows
  ActiveSupport's default English inflections (`src/helpers/inflector.rs`), checked against
  activesupport 8.1.4.
- `db/schema.rb` is found upward from the working directory and read once per run
  (`src/helpers/schema.rs`, rubocop-rails' SchemaLoader), for Rails/UniqueValidationWithoutIndex and
  Rails/UnusedIgnoredColumns. `config/database.yml` (from the working directory) and `DATABASE_URL`
  set the database for Rails/BulkChangeTable when its `Database` is unset.
- Some Rails corrections that splice string content into new code are withheld when that content is
  not inert there, where RuboCop writes it unescaped; see the deliberate differences in
  docs/known-gaps.md.

## rubocop-rspec family specifics

- rubocop-rspec, rubocop-rspec_rails, rubocop-factory_bot and rubocop-capybara are four native
  plugins, each loaded by its own `plugins:` entry. Shared code lives in `src/helpers/rspec.rs`
  (Language, the ExampleGroup/Example/Hook concepts and the mixins), `src/helpers/factory_bot.rs`
  and `src/helpers/capybara.rs` (CssSelector, CssAttributesParser, CapybaraHelp).
- `RSpec: Language` (the DSL names: example groups, examples, hooks, helpers, includes, shared
  groups, subjects, expectations) is read from the resolved config of each file, once per config,
  so a project's own aliases (`RSpec: Language: Examples: Regular: [scenario]`, inherited or merged
  like any department setting) apply to every RSpec and RSpecRails cop.
- A cop's config is merged with its department's (`RSpec:`, `FactoryBot:`, `Capybara:`,
  `Capybara/RSpec:`), as RuboCop's `Config#for_badge`: the department `Include` (for RSpec,
  `**/*_spec.rb` and `**/spec/**/*`) applies to each cop that has none of its own, and department
  and cop `Exclude` lists are unioned.
- `Capybara/RSpec` is a nested department: `Capybara/RSpec/HaveSelector` and so on. `--only
  Capybara` does not select them (RuboCop's department of such a cop is `Capybara/RSpec`).
- rubocop-rspec_rails requires rubocop-rspec: RSpecRails/AvoidSetupHook includes one of its mixins.
  Without rubocop-rspec a run that enables that cop (`NewCops: enable`) stops as in RuboCop
  (`uninitialized constant RuboCop::Cop::RSpec::InsideExampleGroup`, exit 2); the other cops run.
- RSpec/SpecFilePathFormat's `EnforcedInflector: active_support` uses ActiveSupport's default
  inflections (`src/helpers/inflector.rs`); an `InflectorPath` file is not evaluated.
- rubocop-inflector (a `require:` gem, not a plugin) prepends into RSpec/SpecFilePathFormat's class
  so it underscores with ActiveSupport and the project's own acronyms. A `require:`d gem whose code
  names the class of a cop rbcop implements starts the RuboCop fallback, which runs that cop when
  its class turns out patched (#819, #809); rbcop's port then does not.
- rubocop-rspec's obsoletion file is vendored as `config/plugins/rubocop-rspec-obsoletion.yml`.
- Corrections that would write string or symbol content into new literals are withheld when that
  content is not inert; see docs/known-gaps.md.
- The four plugins share one oracle set (`oracle-rspec`, recorded with `config/all-cops-rspec.yml`)
  and one `scripts/check-plugins.sh` iteration (`rspec`), which also checks Metrics/BlockLength
  (rubocop-rspec's config adds spec files to its Exclude) and mastodon under its own `.rubocop.yml`.

## rubocop-i18n specifics

- Its cops live in two nested departments, `I18n/GetText` and `I18n/RailsI18n`. The gem's default.yml
  has an `Enabled: false` entry for each department and an `Enabled: true` one for each cop.
- Shared code is in `src/helpers/i18n.rs`: the decorator lists, the sentence search of the two
  DecorateString cops and the string search of the formatting cops.
- `[[:upper:]]`, `[[:alpha:]]` and `[[:blank:]]` are Unicode classes in Ruby, whose tables are Unicode 17's;
  the regex crate's are Unicode 16's, so `i18n.rs` adds the difference. I18n/RailsI18n/DecorateString's
  own `Regexp` setting gets the same classes.
- I18n/GetText/DecorateFunctionMessage looks for `:str` in the message node's `inspect`, so a method or
  variable whose name starts with `str` (`raise foo.strip`) counts as a string, as in the gem.
- Where the gem raises (a string passed to `foo.()`, a binary file's string with bytes above 127, a
  `Regexp` that does not compile) rbcop reports the same cop error and no offense.
- I18n/GetText/DecorateString ships with `AutoCorrect: false`. Turned on, it can wrap a line of a shell
  heredoc together with the line's newline, which leaves a syntax error; rbcop does not save that
  (docs/known-gaps.md).

## Plugins left to the fallback

rubocop-require_tools 0.3.0 (MIT, the newest release; fastlane requires it) has one cop,
Require/MissingRequireStatement, and rbcop does not port it (#1002): its offenses are not a function
of the source and the config. For every file the cop forks the RuboCop process, runs
`Kernel.require` and `Kernel.require_relative` there on what the file requires, and asks
`Object.const_get` for the constants the file names. So the answer depends on

- the Ruby version, and which gems and files its load path finds, at which versions;
- what the RuboCop process has loaded by then: the constants of RuboCop's dependencies, the other
  plugins and the `require:`d files count as found. With `csv` and `pp` loaded first, a file that uses
  them without a `require` loses its `CSV` and `PP` offenses;
- what the required code does when it runs: it can define constants dynamically, autoload them,
  raise, or write files.

The cop also prints `Note: Could not load <file>:`, Ruby's own message for the exception and a third line
to stdout. None of this can be reproduced without running that Ruby, so the cop goes to the RuboCop
fallback, which is close but not exact for the same reason: on fastlane (1,448 files) RuboCop
reports 1,564 offenses and the fallback 1,563. The one missing is a `Timeout::Error` in
fastlane_core/lib/fastlane_core/project.rb, a constant the fallback's RuboCop process has loaded and a
plain one has not.

## rubocop-shopify specifics

rubocop-shopify is Shopify's style guide: a config file, `rubocop.yml`, that projects take with
`inherit_gem: { rubocop-shopify: rubocop.yml }`. Since 3.0 the gem is also a plugin with two cops,
and its `rubocop.yml` lists it under `plugins:`, so every project on 3.x loads the plugin.

- The cops are Lint/NoReturnInMemoization and Style/ProcCaseWhen. The gem registers them in
  RuboCop's own departments, so the plugin has no department (its `added` list in
  `src/helpers/cop_registry.rs` says which plugin they belong to). Without the plugin they do not
  exist: a config that names one gets RuboCop's unrecognized-cop error, and `--show-cops` does not
  list them.
- `rubocop.yml` is an ERB template and is not vendored: rbcop reads it from the installed gem, as
  for any `inherit_gem`, and renders it with `ruby -rerb` (docs/known-gaps.md, "ERB in config
  files"). It turns on cops by RuboCop version (`rubocop_version >= "1.91.0"`), reading the version
  from `Gem.loaded_specs`, which rbcop answers with the RuboCop release it implements.
- The vendored `config/plugins/rubocop-shopify.yml` is the gem's `config/default.yml`: the two
  cops' entries and nothing else.

**A project on rubocop-shopify 2.x** (2.18.0 is the last) gets the gem's config and nothing more,
in rbcop as in RuboCop: 2.x has no cops, is not a plugin, and its `rubocop.yml` has no `plugins:`
or `require:`. rbcop reads that `rubocop.yml` from the installed 2.x gem, so the project keeps the
rules of the version it locked, no shopify cop runs, and RuboCop is not started. The template
requires a file from the gem's lib (`rubocop/shopify/gem_version_string_comparable_backport`), so
the gem has to be installed where `ruby` finds it, which `inherit_gem` needs anyway. The scenario
`tests/scenarios/shopify_2x_config` carries 2.18.0's files and checks exactly that. `plugins:
rubocop-shopify` with 2.x installed stops RuboCop (`cannot load such file -- rubocop-shopify`: the
gem has no such file and no plugin class); rbcop loads its native 3.1.0 plugin instead, as it does
not look at the installed gem of any native plugin.

A project on 3.0.0 or 3.0.1 has a gem without Style/ProcCaseWhen (added in 3.0.2): rbcop runs
3.1.0's two cops all the same.

## The standard family

standard (the `standardrb` gem) ships its rules as three plugin gems, and projects that run them
through RuboCop list those gems under `plugins:`. None has a `config/default.yml`: each plugin
class hands RuboCop its rules itself, so rbcop ports the three classes (`src/config/object_rules.rs`
for the two that build their rules) and vendors their config files as
`config/plugins/standard-*.yml`.

- **standard-custom** has one cop, Standard/BlockSingleLineBraces, and its rules are the file
  `config/base.yml`.
- **standard-performance** has no cops. Its plugin class loads rubocop-performance's cops (without
  running rubocop-performance's own plugin class) and returns its `config/base.yml` with, for every
  cop the file names, the parameters of rubocop-performance's `config/default.yml` that the file
  leaves out. Below TargetRubyVersion 2.3 the file is `config/ruby-<version>.yml` instead, which
  inherits from the next one up. So `plugins: standard-performance` alone gives a project the
  Performance department with standard's choice of enabled cops: it is not a config-only gem, and
  without this port rbcop started RuboCop for it.
- **standard-rails** does the same with rubocop-rails, and then removes what rubocop-rails' config
  sets for RuboCop's own cops (Lint/SafeNavigationChain and three more) and
  `AllCops: MigratedSchemaVersion`. Its `target_rails_version` plugin option
  (`plugins: [{standard-rails: {target_rails_version: 7.0}}]`) becomes `AllCops: TargetRailsVersion`.
  rubocop-rails' own plugin class is what makes `AllCops` accept that parameter, so with
  standard-rails alone RuboCop warns `AllCops does not support TargetRailsVersion parameter`
  wherever it is set, and so does rbcop; the version is used all the same.

The upstream plugin counts as a loaded feature, not a plugin: `-V` lists it
(`  - rubocop-performance 1.27.0`), extension suggestions leave it out, a `Performance/` cop in the
config is not reported as extracted.
`require: standard-performance` is the same as `plugins:` after RuboCop's warning that the
extension supports plugins, as for every plugin gem.

The two gems pin the plugin they configure more tightly than rbcop does: standard-performance
1.9.0 requires `rubocop-performance ~> 1.26.0` and standard-rails 1.6.0 requires
`rubocop-rails ~> 2.34.0`, where rbcop implements rubocop-performance 1.27.0 and rubocop-rails
2.38.0, the versions in the table above. A project with either gem therefore has an older plugin
in its lockfile than the one whose cops rbcop runs (docs/known-gaps.md). For rubocop-performance
the two `config/default.yml` files are identical and 13 cop files differ; for rubocop-rails the
two configs name the same cops with different `Include` patterns for a few. The scenario
`tests/scenarios/standard_performance` carries the released gem and is recorded with the pinned
rubocop-performance, which works because the gem's Ruby runs unchanged on 1.27.0.
standard-rails 1.6.0 does not run on rubocop-rails 2.38.0 at all (it calls
`RuboCop::Rails::MigrationFileSkippable.apply_to_cops!`, which 2.38.0 no longer has), so it has
unit tests and differential runs against RuboCop with rubocop-rails 2.34.3, and no recorded
scenario.

standard itself, `require: standard` and `inherit_gem: standard: config/base.yml`, is the next
section.

## standard's directive comments

standard (the `standardrb` gem) is not a plugin rbcop implements, but the setup its README gives
for running its rules through RuboCop, `require: standard`, runs its `lib/standard/rubocop/ext.rb`,
which patches RuboCop. rbcop does what that patch does (`src/directives.rs`), from the config that
`require:`s `standard` (or `standard/rubocop/ext`) on:

- `# standard:disable Cop`, `# standard:enable Cop` and `# standard:todo Cop` are directives, the
  same as their `# rubocop:` forms: departments, `all`, `--` reasons, Lint/RedundantCopDisableDirective,
  Lint/RedundantCopEnableDirective, Lint/MissingCopEnableDirective, Style/DirectiveScope.
- standard's pattern replaces RuboCop's for both keywords: only `disable`, `enable` and `todo`
  with a cop list are directives. `push`, `pop`, `disable-next`, `enable-next`, `todo-next` and
  `next` are plain comments with either keyword, and Lint/CopDirectiveSyntax reports the
  `# rubocop:` ones as malformed.
- Lint/AssignmentInCondition's message is standard's: `Wrap assignment in parentheses if intentional`.
- The patch is global and lasts the run. RuboCop loads a file's config when the file's turn comes,
  so the files inspected before a subdirectory's config requires standard keep RuboCop's pattern,
  and every file after it, in any directory, gets standard's.

`plugins: standard` fails in both (standard is not a lint_roller plugin), `inherit_gem: standard:
config/base.yml` alone loads no Ruby, and standard-custom and standard-performance (the section
above) do not touch directives. Without a `require:` of standard, `# standard:` comments are plain comments. The
behaviour was recorded with standard built from standardrb/standard a7199b91 (1.57.0's lib with
`rubocop ~> 1.92.0`, unreleased); the released 1.57.0 does not load in RuboCop 1.93.0
(docs/known-gaps.md). The scenarios (`tests/scenarios/standard_directives*`) carry a trimmed copy
of the gem (docs/porting-cops.md).

## Porting a plugin

1. Pin the version: the newest release whose gemspec accepts RuboCop 1.93.0. Install it with the
   rbenv Ruby on every machine that runs the oracle (same version on all) and add it to the table above.
2. Vendor its `config/default.yml` as `config/plugins/<gem>.yml`, add an entry to `NATIVE_PLUGINS`,
   regenerate `src/autocorrect/registry.tsv`, and add `config/all-cops-<plugin>.yml` (oracle config)
   and `config/plugin-<plugin>.yml` (autocorrect gate config).
3. Record oracles with the plugin on every corpus:
   `CONFIG=$PWD/config/all-cops-<plugin>.yml scripts/oracle.sh $RBCOP_CORPUS/<c> $ORACLES/oracle-<plugin>/<c>.txt`
   for the nine corpora and the corpus2 projects (oracle dir next to `$RBCOP_ORACLE`).
   `oracle.sh` exits 1 and leaves no `<c>.txt` when RuboCop did not report every file: an exception
   RuboCop does not rescue (SystemStackError) ends its run with exit 1, like offenses do. Cop errors
   (`An error occurred while ...`) are no failure: they go to `<c>.txt.crashes`, as before. After an
   abort, run RuboCop on the files the message lists, one at a time and then with `--only`, to find
   the cop and the file. If RuboCop itself is at fault, add the pair to `config/oracle-aborts.tsv`
   (corpus, cop, file, and a comment saying why) and record again: the cop is then excluded on that
   file, the pair is added to `<c>.txt.crashes`, which `check-cops.sh` skips, and
   `check-autocorrect.sh` leaves the file out when that cop runs. Name the corpus directory as the
   list does. An entry whose file the corpus does not have stops the recording.
4. Record the gem's spec examples into `tests/spec_corpus` from the gem's source at the pinned tag:
   `PLUGIN=<gem> scripts/record-spec-corpus.sh <gem-src>` (only that plugin's cop dirs are replaced).
   A gem tested with Minitest (`test/rubocop/cop`, rubocop-minitest) is extracted by running its
   tests with the installed gem (scripts/extract_minitest_corpus.rb).
5. Port the cops as in docs/porting-cops.md (Ruby source in the installed gem). Quick loop:
   `SPEC_CORPUS_ONLY=<Dept>_ cargo test --release --test spec_corpus`.
6. Add the plugin to the loop in `scripts/check-plugins.sh`, which `scripts/ci.sh` runs: offenses on
   all corpora must match the plugin oracles exactly, and `-A` must match live RuboCop.
