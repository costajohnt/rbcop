#!/bin/sh
# One fuzz round for the nightly gate (#918): 4 batches of 500 variants, plus -A on 60 of each and
# their syntax errors under target Rubies 2.7 and 3.2 (targets.rb), then 4,000 nested expressions
# under a safe -a (broken.rb).
# usage: RBCOP_CORPUS=... RUBOCOP=... scripts/fuzz/nightly.sh <out-base-dir> [rng-seed]
# The seed defaults to the date (YYYYMMDD0), so every night tests other variants; pass a printed
# seed to repeat that night. Needs target/release/rbcop built.
# Last line: `fuzz: ok seed N`, or `fuzz: FAILED seed N, see <dir>` and exit 1. It passes only when
# every batch printed every result line with no difference, rbcop error or slow file, so a step that
# dies fails the round. A round that passes removes its files.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
seed=${2:-$(date +%Y%m%d)0}
mkdir -p "$1"
base=$(cd "$1" && pwd)/$seed
rm -rf "$base"
mkdir -p "$base"
. "$here/../rubocop.sh"
export RUBOCOP="$rubocop_cmd"
# RuboCop never stands in for rbcop here.
export RBCOP_FALLBACK=0

fail() {
  echo "fuzz: FAILED seed $seed, see $base"
  exit 1
}
sh "$here/round.sh" "$base" r "$seed" 4 500 || { tail -n 20 "$base/r.log"; fail; }
for i in 1 2 3 4; do
  rbenv exec ruby "$here/ac.rb" "$base/r-$i" 60 "$((seed + i))" >> "$base/r.log" 2>&1 || true
done
rbenv exec ruby "$here/targets.rb" "$base/r-1" "$base/r-2" "$base/r-3" "$base/r-4" >> "$base/r.log" 2>&1 || true
rbenv exec ruby "$here/broken.rb" "$base/broken" 4000 "$seed" >> "$base/r.log" 2>&1 || true
cat "$base/r.log"
# want LINE COUNT: the log has exactly COUNT lines matching LINE.
want() { [ "$(grep -cE "$1" "$base/r.log")" = "$2" ] || fail; }
want '^all: rubocop [1-9][0-9]* rbcop [0-9]+ diff 0$' 4
want '^default: rubocop [1-9][0-9]* rbcop [0-9]+ diff 0$' 4
want '^slow files \(>5s\): 0$' 4
want '^ac: 60 files, report diff 0, files differing 0 $' 4
want 'rbcop errors not in RuboCop: [1-9]' 0
want '^target (2\.7|3\.2): 2000 files, RuboCop rejects [1-9][0-9]*, only one tool rejects 0$' 2
want '^broken: [1-9][0-9]* files, bad 0$' 1
rm -rf "$base"
echo "fuzz: ok seed $seed"
