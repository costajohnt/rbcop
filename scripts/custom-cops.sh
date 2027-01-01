#!/bin/sh
# Record RuboCop with a plugin whose cops are in departments that exist already (tests/custom_cops:
# acme.rb is examples/custom_cops.rs in Ruby) for tests/custom_cops.rs. Each line of `cases` gives
# expected/<name>.txt: the output, the messages, then the exit status.
# usage: scripts/custom-cops.sh [name...]   (RuboCop from $RUBOCOP, see scripts/rubocop.sh)
set -eu
. "$(dirname "$0")/rubocop.sh"
dir=$(cd "$(dirname "$0")/.." && pwd -P)/tests/custom_cops
mkdir -p "$dir/expected"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
set -f # the cases' patterns are RuboCop's
grep -v '^#' "$dir/cases" > "$tmp/cases"
while read -r name args; do
  case " ${*:-$name} " in *" $name "*) ;; *) continue ;; esac
  status=0
  # shellcheck disable=SC2086 # arguments, separated by spaces
  (cd "$dir/project" && rubocop --cache false $args > "$tmp/out" 2> "$tmp/err" < /dev/null) || status=$?
  # Of the whole registry, its order and counts: the parameters are tests/show_cops' to compare.
  if [ "$name" = show_cops ]; then
    grep -v '^ ' "$tmp/out" > "$tmp/names"
    mv "$tmp/names" "$tmp/out"
  fi
  {
    cat "$tmp/out"
    echo "--- stderr"
    cat "$tmp/err"
    echo "--- exit $status"
  } | sed "s|$dir/project|<project>|g" > "$dir/expected/$name.txt"
  echo "$name: $(wc -l < "$dir/expected/$name.txt" | tr -d ' ') lines, exit $status"
done < "$tmp/cases"
