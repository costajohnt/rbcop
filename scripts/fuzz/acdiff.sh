#!/bin/sh
# Run `rubocop -A` and `rbcop -A` (default config) on copies of one file; diff reports and results.
# usage: scripts/fuzz/acdiff.sh <file>   (RuboCop from $RUBOCOP, see scripts/rubocop.sh)
set -eu
. "$(dirname "$0")/../rubocop.sh"
root=$(cd "$(dirname "$0")/../.." && pwd)
w=$(mktemp -d)
mkdir "$w/a" "$w/b"
printf '3.4\n' > "$w/a/.ruby-version"
printf '3.4\n' > "$w/b/.ruby-version"
cp "$1" "$w/a/t.rb"
cp "$1" "$w/b/t.rb"
rs=0
bs=0
(cd "$w/a" && rubocop -A --force-default-config --cache false --format emacs t.rb > ../a.raw 2> ../a.err) || rs=$?
(cd "$w/b" && RBCOP_TEST_KEEP_BROKEN=1 "$root/target/release/rbcop" -A --force-default-config --format emacs t.rb > ../b.raw 2> ../b.err) || bs=$?
# Two failed runs leave the same file. Status 2 is also a cop error, whose run counts.
for r in "rubocop $rs a" "rbcop $bs b"; do
  # shellcheck disable=SC2086 # words
  set -- $r
  if [ "$2" -gt 2 ] || { [ "$2" = 2 ] && ! grep -q '^An error occurred while' "$w/$3.err"; }; then
    echo "acdiff: $1 exited $2: $(tail -n 1 "$w/$3.err")" >&2
    rm -rf "$w"
    exit 1
  fi
done
for s in a b; do sed "s|^$w/$s/||; s|^/private$w/$s/||" "$w/$s.raw" | sort > "$w/$s.out"; done
if diff "$w/a.out" "$w/b.out" && cmp -s "$w/a/t.rb" "$w/b/t.rb"; then
  echo same
else
  diff "$w/a/t.rb" "$w/b/t.rb" | cat -vt || true
fi
rm -rf "$w"
