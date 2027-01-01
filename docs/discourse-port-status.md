# rubocop-discourse port status

rubocop-discourse 4.6.0 (https://github.com/discourse/rubocop-discourse, tag v4.6.0) runs as a native
plugin: all 31 cops are ported. Cops not ported go to the RuboCop fallback like any unimplemented cop
(`src/cli/fallback.rs`). The wiring follows rubocop-graphql's: vendored
`config/plugins/rubocop-discourse.yml` and its MIT license, `NATIVE_PLUGINS`, registry.tsv,
cop_docs.txt, `config/all-cops-discourse.yml`, `config/plugin-discourse.yml`, a `discourse` iteration
in `scripts/check-plugins.sh` and the ci.yml `GEMS` pins (the gem and rubocop-discourse-base 1.0.0).

## Notes

- The cops live in `src/cops/discourse/` (`Discourse/Plugins/*` as `plugins_*.rs`,
  `Discourse/Services/*` as `services_*.rs`), their shared code in `src/helpers/discourse.rs`.
- Discourse/FabricatorShorthand has no default.yml entry; registry.tsv lists it, as it does
  GraphQL/PrepareMethod. The gem's `stree-compat.yml` is what sets its Include.
- `plugins: rubocop-discourse` loads the gem's own `config/default.yml` only. The gem requires parts
  of rubocop-rspec's code, but does not load it (or rubocop-rails, rubocop-capybara,
  rubocop-factory_bot, rubocop-rspec_rails) as a plugin: none of their cops or defaults join.
- `inherit_gem: rubocop-discourse: <file>` reads the yml files of the installed gem, and through them
  those of rubocop-discourse-base, so both gems must be installed, as for RuboCop. `stree-compat.yml`
  names rubocop-discourse, rubocop-rspec, rubocop-rspec_rails, rubocop-capybara, rubocop-factory_bot
  and rubocop-rails under `plugins:`, all native.
- Discourse/NoIterationOverRSpecDefinitions and Discourse/RequestSpecStructure (both off by default)
  subclass rubocop-rspec's Base, which reads `RSpec: Language`. Only rubocop-rspec's default.yml sets
  that, so without that plugin both cops raise in RuboCop on every file, and in rbcop. The oracle and
  gate configs therefore load rubocop-rspec too.
- Three cops (NoJsonParseResponse, NoTimeNewWithoutArgs, TimeEqMatcher) define a pre-1.0
  `autocorrect` method that RuboCop never calls: they correct nothing.
- Discourse/Services/EmptyLinesAroundBlocks keeps one list where it means to keep two
  (`corrected_after` returns `@corrected_before`), compared structurally: a block equal to one already
  corrected gets no blank line from its neighbour. The port does the same.
- Discourse/Services/GroupKeywords replaces the text between two steps even when that changes
  nothing (a trailing comment before the blank line). The offense is then `[Correctable]` and stays.
- Discourse/Plugins/CallRequiresPlugin reads the parent controller's file, and that one's parents.
  A parent file with the text `rubocop` anywhere in it always counts as calling `requires_plugin`: the
  nested check raises on it in RuboCop, which drops the error.
  As with RuboCop's own result cache, a cached result does not notice an edit to such a file.
  Discourse/RequestSpecStructure's result depends on which controllers exist: their paths are part of
  the cache key, as in the cop's `external_dependency_checksum`.
- The gem loads parts of ActiveSupport, which adds `blank?`, `duplicable?`, `presence` and `present?`
  to `Object`. When it is loaded before rubocop-graphql they count as GraphQL conflict names
  (`src/helpers/graphql.rs`, scripts/check-graphql-conflict-names.sh).

## Known differences from RuboCop

- ActiveSupport's `String#blank?` also replaces RuboCop's own while the gem is loaded. The two differ
  on a line that holds only non-ASCII white space (blank to ActiveSupport) or NUL (blank to RuboCop).
  The plugin's cops use ActiveSupport's; RuboCop's core cops keep RuboCop's in rbcop.
- A controller whose parent class is looked up as its own file (`Admin::UsersController <
  UsersController` in `admin/users_controller.rb`, with no `requires_plugin`) sends
  Discourse/Plugins/CallRequiresPlugin into endless recursion: RuboCop's whole run ends with
  SystemStackError. rbcop reports a cop error for that file and goes on. mastodon's
  `app/controllers/admin/disputes/strikes_controller.rb` is one: `config/oracle-aborts.tsv` lists it,
  and `scripts/oracle.sh` records mastodon with that cop excluded on that file (docs/known-gaps.md).
- Discourse/FabricatorShorthand writes the symbols it found unquoted. For a name that is not a plain
  identifier (`fab!(:"a b") { Fabricate(:c) }`) that turns the symbol's text into code, so rbcop
  reports the offense and withholds the correction (docs/known-gaps.md, "Deliberate differences").
- With both RSpec::Base cops on but not rubocop-rspec, the two cops' errors on one node come in the
  other order on stderr.

## Spec corpus

`PLUGIN=rubocop-discourse scripts/record-spec-corpus.sh <clone at v4.6.0>` (it loads rubocop-rspec
too). The gem keeps its specs in `spec/lib/rubocop/cop`; six cops have none, and are covered by the
`discourse_cops` scenario. Eight examples are not extracted: CallRequiresPlugin's four that read the
gem's fixture controllers and RequestSpecStructure's four with message templates. The scenario covers
both cops with controllers on disk.

## Pending on the CI host (owner)

As for rubocop-graphql, before this merges the CI host needs:

1. The gems beside the other plugin pins: `gem install --no-document --ignore-dependencies
   rubocop-discourse -v 4.6.0` and `rubocop-discourse-base -v 1.0.0`. Until then every script that
   sources `scripts/rubocop.sh` stops at its `-V` pin check.
2. The oracle set `oracle-discourse`, recorded with `config/all-cops-discourse.yml` for the nine
   corpora and the corpus2 projects (docs/plugins.md, "Porting a plugin", step 3).
3. The FRESH gate, whose check-plugins discourse iteration must print `diff 0` on every corpus.

## Batches

| Batch | Cops | Status |
|---|---:|---|
| D1 | 8 | ported |
| D2 | 8 | ported |
| D3 | 7 | ported |
| D4 | 8 | ported |

## Cops

| Cop | Batch | Correctable | Spec corpus variants | Status |
|---|---|---|---:|---|
| Discourse/NoChdir | D1 | no | 0 | ported |
| Discourse/NoDirectMultisiteManipulation | D1 | no | 0 | ported |
| Discourse/NoMockingJobs | D1 | no | 1 | ported |
| Discourse/NoNokogiriHtmlFragment | D1 | no | 0 | ported |
| Discourse/NoResetColumnInformationInMigrations | D1 | no | 1 | ported |
| Discourse/NoTimeNewWithoutArgs | D1 | no | 0 | ported |
| Discourse/NoURIEscapeEncode | D1 | no | 0 | ported |
| Discourse/NoUnsandboxedPdfReader | D1 | no | 1 | ported |
| Discourse/NoAddReferenceOrAliasesActiveRecordMigration | D2 | no | 1 | ported |
| Discourse/NoJsonParseResponse | D2 | no | 0 | ported |
| Discourse/Plugins/NamespaceConstants | D2 | no | 1 | ported |
| Discourse/Plugins/NamespaceMethods | D2 | no | 1 | ported |
| Discourse/Plugins/NoMonkeyPatching | D2 | no | 1 | ported |
| Discourse/Plugins/UsePluginInstanceOn | D2 | no | 1 | ported |
| Discourse/Plugins/UseRequireRelative | D2 | no | 1 | ported |
| Discourse/UseSafeZipReader | D2 | no | 1 | ported |
| Discourse/NoDynamicGsubReplacement | D3 | no | 1 | ported |
| Discourse/NoMixingMultisiteAndStandardSpecs | D3 | no | 1 | ported |
| Discourse/NoNetHttpSettingsInStartBlock | D3 | no | 1 | ported |
| Discourse/NoTlsVerificationBypass | D3 | no | 1 | ported |
| Discourse/OnlyTopLevelMultisiteSpecs | D3 | no | 1 | ported |
| Discourse/TimeEqMatcher | D3 | no | 1 | ported |
| Discourse/UseSafeHttpClient | D3 | no | 1 | ported |
| Discourse/FabricatorShorthand | D4 | yes | 1 | ported |
| Discourse/NoIterationOverRSpecDefinitions | D4 | no | 1 | ported |
| Discourse/NoSystemSpecMetadata | D4 | yes | 1 | ported |
| Discourse/Plugins/CallRequiresPlugin | D4 | no | 1 | ported |
| Discourse/RequestSpecStructure | D4 | no | 1 | ported |
| Discourse/Services/EmptyLinesAroundBlocks | D4 | yes | 1 | ported |
| Discourse/Services/GroupKeywords | D4 | yes | 1 | ported |
| Discourse/Services/MutableAttributeDefault | D4 | yes | 1 | ported |
