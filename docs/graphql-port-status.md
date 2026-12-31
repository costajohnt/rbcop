# rubocop-graphql port status

Tracking issue #838. rubocop-graphql 1.9.0 is ported natively in four batches on the branch
`feat/graphql-plugin`; all 32 cops are ported, and the FRESH gate is pending (below). The plugin is wired as a native plugin (vendored
`config/plugins/rubocop-graphql.yml` and its MIT license, `NATIVE_PLUGINS`, registry.tsv,
cop_docs.txt, `config/all-cops-graphql.yml`, `config/plugin-graphql.yml`, a `graphql` iteration in
`scripts/check-plugins.sh`, the ci.yml `GEMS` pin) and the cops not ported yet go to the RuboCop
fallback like any unimplemented cop (`src/cli/fallback.rs`). `scripts/check-plugins.sh` checks only the
cops `src/cops` implements, so each batch extends the gate by landing its cops.

## Per batch

1. Port the batch's cops into `src/cops/graphql/` (Ruby source: the gem's
   `lib/rubocop/cop/graphql/` and `lib/rubocop/graphql/`). Shared code goes in
   `src/helpers/graphql.rs`; a helper belongs to the batch that writes it, and later batches reuse
   or extend it.
2. Spec corpus: record the gem's specs at v1.9.0 into a scratch tree
   (`git clone --depth 1 --branch v1.9.0 https://github.com/DmitryTsepelev/rubocop-graphql`, then
   `PLUGIN=rubocop-graphql scripts/record-spec-corpus.sh <clone>`; the gem is tested with RSpec, so
   scripts/extract_cold_corpus.rb reads its specs) and commit only the `tests/spec_corpus/GraphQL_<Cop>/`
   directories of the batch's cops. Every committed variant is checked, so directories of unported
   cops stay out.
3. `SPEC_CORPUS_ONLY=GraphQL_ cargo test --release --test spec_corpus`, a scratch comparison with
   RuboCop 1.92.2 and rubocop-graphql 1.9.0 on hand-written files for each cop, then the FRESH remote
   gate: its check-plugins graphql iteration must show the batch's cops and `diff 0` on every corpus.
4. Update the tables below and the docs/plugins.md row.

## Notes for every batch

- The department's default `Include` is `**/graphql/**/*` (and narrower per cop), so on the corpora
  only paths with a `graphql` directory are inspected; graphql-ruby (corpus2) is the corpus where
  the cops fire, and check-plugins adds it to the `-A` pass for this plugin.
- GraphQL/PrepareMethod has no default.yml entry; it is registered from registry.tsv
  (`cop_registry::register_plugin`), the spec recorder adds it from registry.tsv for this plugin
  only, and the `graphql_prepare_method` scenario covers its EnforcedStyle settings. The config
  validator accepts such a cop's name in `.rubocop.yml` once its plugin is loaded.
- The gem's specs live under `spec/rubocop/cop/graphql/`; the extractor maps the `GraphQL`
  department to that directory and, for this department only, reads the specs'
  `let(:config) { RuboCop::Config.new(...) }` as the cop's config. The corpus has 32 cop
  directories and 50 variants holding 496 of the specs' 497 examples; the one left out has the same
  source and config as another GraphqlName example, so the recorder writes it once.
- Field::CONFLICT_FIELD_NAMES is built from `Object.instance_methods` when the gem loads, so it
  depends on what was required first. `src/helpers/graphql_conflict_names.txt` is the set with only
  RuboCop loaded. Of the native plugins rubocop-sorbet and rubocop-discourse change it. The latter
  loads ActiveSupport's core extensions, whose `blank?`, `duplicable?`, `presence` and `present?`
  count when it is loaded before rubocop-graphql. rubocop-sorbet loads `pp`, which adds
  `pretty_inspect`, `pretty_print`, `pretty_print_cycle`, `pretty_print_inspect` and
  `pretty_print_instance_variables`, so those count when rubocop-sorbet is loaded before
  rubocop-graphql (`cop_registry::loaded_before`; scenarios `graphql_conflict_sorbet_first` and
  `graphql_conflict_graphql_first`). `require: pp` does not count: RuboCop requires plugins first.
  A `require:`d gem of the project's own that adds methods to Object is not modelled. The CI
  `fixtures` job runs `scripts/check-graphql-conflict-names.sh`, which compares both sets with the
  gem on CI's Ruby.
- `__FILE__` is a parser `str` holding the file's path; the cops that match `str` take it as one
  (`graphql::str_value`).
- README.md and docs/migration.md list rubocop-graphql among the natively run plugins (G4).

## Known behaviours shared with RuboCop

- With `GraphQL/OrderedFields: Groups: false`, `-A` with OrderedFields and MultipleFieldDefinitions
  together never finishes in RuboCop or rbcop: the corrections undo each other and the file keeps
  growing. `config/all-cops-graphql.yml` and `config/plugin-graphql.yml` keep the default
  `Groups: true`, and no fixture sets it to false with both cops.
- On a class whose fields both precede and follow a resolver, FieldDefinitions loops under `-A`
  in both tools ("Infinite loop detected").
- GraphQL/ExtractType with `MaxFields` of 0 or less raises in RuboCop when a prefix group empties
  (`nil.node`); rbcop reports the same cop error and drops the class's remaining groups
  (scenario `graphql_extract_type_max_zero`).

## Pending on the CI host (owner)

Do not merge this branch before these steps: merging first would stop every corpus-tier script on
the CI host at the `scripts/rubocop.sh` `-V` pin check, and `scripts/check-plugins.sh` at the
missing `oracle-graphql` directory.

The FRESH remote gate has not run for any batch. Before it can, the CI host needs:

1. rubocop-graphql 1.9.0 installed beside the other plugin pins in `~/rubocop-1.92.2`
   (`gem install --no-document --ignore-dependencies rubocop-graphql -v 1.9.0` into that gem home;
   its runtime dependencies, rubocop and lint_roller, are already there). Every script that sources
   `scripts/rubocop.sh` compares `rubocop -V` with the docs/plugins.md table, so until the gem is
   installed those scripts stop on the CI host.
2. The oracle set `oracle-graphql`, next to `$RBCOP_ORACLE` like the other plugin sets:
   `CONFIG=$PWD/config/all-cops-graphql.yml scripts/oracle.sh $RBCOP_CORPUS/<c> $ORACLES/oracle-graphql/<c>.txt`
   for the nine corpora and the corpus2 projects. `scripts/check-plugins.sh` exits at the graphql
   iteration while that directory is missing.
3. Then the FRESH gate (`scripts/ci.sh` with the corpus tier), whose check-plugins graphql iteration
   must print `diff 0` for the ported cops on every corpus.

## Batches

| Batch | Cops | Helpers it owns | Status |
|---|---:|---|---|
| G1 | 12 | `graphql` (Field, Argument, Kwargs, Block, DescriptionMethod, SchemaMember body, SnakeCase) | ported |
| G2 | 8 | `graphql::walk`, `class_full_name`, `block_owners`, `field_statement` | ported |
| G3 | 7 | `graphql::schema_member_body`, `find_method_definition`, `resolver_method_name`, `is_conflict_field_name`, `is_sorbet_signature`, `left_siblings`, `argument_keyword` | ported |
| G4 | 5 | `graphql::range_including_heredoc`, `declaration`, `swap_range`, `correct_order`, `source_range_with_comment`, `parser_block_at`, `parent_block`, `field_node` | ported |

## Cops

| Cop | Batch | Correctable | Spec corpus variants | Status |
|---|---|---|---:|---|
| GraphQL/ArgumentDescription | G1 | no | 1 | ported |
| GraphQL/ArgumentName | G1 | no | 1 | ported |
| GraphQL/ContextWriteInType | G1 | no | 1 | ported |
| GraphQL/ExtractInputType | G1 | no | 1 | ported |
| GraphQL/FieldDescription | G1 | no | 1 | ported |
| GraphQL/FieldName | G1 | yes | 1 | ported |
| GraphQL/GraphqlName | G1 | no | 1 | ported |
| GraphQL/LegacyDsl | G1 | no | 1 | ported |
| GraphQL/MaxComplexitySchema | G1 | no | 1 | ported |
| GraphQL/MaxDepthSchema | G1 | no | 1 | ported |
| GraphQL/UnnecessaryArgumentCamelize | G1 | no | 1 | ported |
| GraphQL/UnnecessaryFieldCamelize | G1 | no | 1 | ported |
| GraphQL/ArgumentUniqueness | G2 | no | 1 | ported |
| GraphQL/DisallowedTypes | G2 | no | 8 | ported |
| GraphQL/ExtractType | G2 | no | 1 | ported |
| GraphQL/FieldUniqueness | G2 | no | 1 | ported |
| GraphQL/NotAuthorizedNodeType | G2 | no | 1 | ported |
| GraphQL/ObjectDescription | G2 | no | 4 | ported |
| GraphQL/PrepareMethod | G2 | yes | 0 | ported |
| GraphQL/ResolverMethodLength | G2 | no | 1 | ported |
| GraphQL/DefaultForOptionalArgument | G3 | no | 1 | ported |
| GraphQL/FieldHashKey | G3 | yes | 1 | ported |
| GraphQL/FieldMethod | G3 | yes | 1 | ported |
| GraphQL/MethodShadowedByResolverMethod | G3 | no | 1 | ported |
| GraphQL/NullabilityMismatch | G3 | no | 1 | ported |
| GraphQL/UnnecessaryFieldAlias | G3 | yes | 1 | ported |
| GraphQL/UselessMethodOption | G3 | no | 1 | ported |
| GraphQL/FieldDefinitions | G4 | yes | 1 | ported |
| GraphQL/MultipleFieldDefinitions | G4 | yes | 1 | ported |
| GraphQL/OrderedArguments | G4 | yes | 1 | ported |
| GraphQL/OrderedFields | G4 | yes | 1 | ported |
| GraphQL/UnusedArgument | G4 | yes | 1 | ported |
