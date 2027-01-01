#!/bin/sh
# rubocop-graphql's Field::CONFLICT_FIELD_NAMES holds Object.instance_methods as the gem loads, so
# it depends on the Ruby and on what was required before it. src/helpers/graphql_conflict_names.txt
# is the set with only RuboCop loaded; rubocop-sorbet loaded first adds pp's methods,
# rubocop-discourse ActiveSupport's (src/helpers/graphql.rs PP_METHODS, ACTIVE_SUPPORT_METHODS). Fails if the gem computes anything else on this Ruby.
# usage: scripts/check-graphql-conflict-names.sh   (rubocop and the plugin pins on the gem path)
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
list=$root/src/helpers/graphql_conflict_names.txt
names() { ruby -e 'ARGV.each { |g| require g }; puts RuboCop::GraphQL::Field::CONFLICT_FIELD_NAMES.map(&:to_s).sort' "$@"; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
names rubocop rubocop-graphql > "$tmp/plain"
names rubocop rubocop-sorbet rubocop-graphql > "$tmp/sorbet"
names rubocop rubocop-discourse rubocop-graphql > "$tmp/discourse"
{ cat "$list"; printf '%s\n' pretty_inspect pretty_print pretty_print_cycle pretty_print_inspect pretty_print_instance_variables; } | LC_ALL=C sort > "$tmp/want-sorbet"
{ cat "$list"; printf '%s\n' blank? duplicable? presence present?; } | LC_ALL=C sort > "$tmp/want-discourse"
status=0
diff "$list" "$tmp/plain" || { echo "graphql conflict names differ from $list (< file, > gem)" >&2; status=1; }
diff "$tmp/want-sorbet" "$tmp/sorbet" || { echo "graphql conflict names with rubocop-sorbet first differ (< port, > gem)" >&2; status=1; }
diff "$tmp/want-discourse" "$tmp/discourse" || { echo "graphql conflict names with rubocop-discourse first differ (< port, > gem)" >&2; status=1; }
[ $status = 0 ] && echo "graphql conflict names: $(wc -l < "$list" | tr -d ' ') match, plus pp's 5 after rubocop-sorbet and ActiveSupport's 4 after rubocop-discourse"
exit $status
