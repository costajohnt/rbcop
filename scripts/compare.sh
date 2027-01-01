#!/bin/sh
# Diff rbcop against real RuboCop on a directory.
# usage: scripts/compare.sh [--project-config] <dir> [Cop1,Cop2,...]
#   default: both run with --force-default-config
#   --project-config: both use the directory's own .rubocop.yml files (plugins must be installed for RuboCop)
#   cops default to every cop rbcop implements
# RuboCop from $RUBOCOP (see scripts/rubocop.sh). Results go to $TMPDIR/rbcop-compare/.
set -eu
. "$(dirname "$0")/rubocop.sh"
mode=--force-default-config
if [ "${1:-}" = "--project-config" ]; then
  mode=
  shift
fi
dir=$(cd "$1" && pwd)
. "$(dirname "$0")/rbcop.sh"
out=${TMPDIR:-/tmp}/rbcop-compare/$(basename "$dir")${mode:+-default}
mkdir -p "$out"
# Lint/RedundantCopDisableDirective is left out of the default: --only rejects it, and both tools
# would then print nothing and compare as "identical".
cops=${2:-}
[ -n "$cops" ] || cops=$(rbcop_only_cops)

# LineLength's [Correctable] tag depends on CheckLineBreakable, which rbcop does not model yet.
# rubocop-md lints Ruby inside Markdown; rbcop does not, so .md results are dropped.
norm() { sed -E '/\.md:[0-9]*:[0-9]*: /d' | sed -E 's/\[Correctable\] (Layout\/LineLength)/\1/' | LC_ALL=C sort; }

cd "$dir"
if [ -n "$mode" ]; then
  # `Lint/Syntax` is reported whatever --only names.
  only="--only $cops"
  pattern=
else
  # --only would force-enable the cops, so run everything the config enables and keep rbcop's cops.
  only=
  pattern=": [CWEFRI]: (\[Correctable\] )?(Lint/Syntax|$(echo "$cops" | tr , '|')): "
fi
rs=0
bs=0
# shellcheck disable=SC2086 # words
rubocop $mode --cache false --format emacs $only . > "$out/rubocop.raw" 2> "$out/rubocop.err" || rs=$?
# shellcheck disable=SC2086
"$bin" $mode --format emacs $only . > "$out/rbcop.raw" 2> "$out/rbcop.err" || bs=$?
for t in rubocop rbcop; do
  { grep -E "$pattern" "$out/$t.raw" || true; } | norm > "$out/$t.txt"
done
# Two failed runs report the same offenses: none. Status 2 is also a cop error, whose run counts.
cop_crashes "$out/rubocop.err" | sort -u > "$out/rubocop.crashes"
failed=
if [ "$rs" -gt 2 ] || { [ "$rs" = 2 ] && [ ! -s "$out/rubocop.crashes" ]; }; then
  failed="rubocop: exit status $rs: $(tail -n 1 "$out/rubocop.err")"
fi
rbcop_failed=$(rbcop_failures "$bs" "$out/rbcop.err" "$out/rubocop.crashes")
if [ -n "$failed$rbcop_failed" ]; then
  [ -z "$failed" ] || echo "compare: $failed" >&2
  [ -z "$rbcop_failed" ] || echo "$rbcop_failed" | sed 's/^/compare: rbcop: /' >&2
  echo "compare: a run failed (see $out/{rubocop,rbcop}.err)" >&2
  exit 1
fi

echo "rubocop: $(wc -l < "$out/rubocop.txt") offenses   rbcop: $(wc -l < "$out/rbcop.txt") offenses"
LC_ALL=C comm -23 "$out/rubocop.txt" "$out/rbcop.txt" | sed 's/^/< /' > "$out/diff.txt"
LC_ALL=C comm -13 "$out/rubocop.txt" "$out/rbcop.txt" | sed 's/^/> /' >> "$out/diff.txt"
if [ ! -s "$out/diff.txt" ]; then
  echo "identical"
  exit 0
fi
echo "only in rubocop (<): $(grep -c '^<' "$out/diff.txt" || true)   only in rbcop (>): $(grep -c '^>' "$out/diff.txt" || true)"
sed -E 's/^([<>]).*: [CWEFRI]: (\[Correctable\] )?([A-Za-z0-9]+\/[A-Za-z0-9\/]+):.*/\1 \3/' "$out/diff.txt" | sort | uniq -c | sort -rn | head -40
echo "details: $out/diff.txt"
exit 1
