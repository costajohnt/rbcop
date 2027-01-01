#!/bin/sh
# Compares ported cops with RuboCop on the project they come from (docs/porting-custom-cops.md):
# both run with --only those cops, in emacs and JSON format, then with -a and -A on copies of the
# files with offenses.
# usage: scripts/port-custom-cops/parity.sh <project dir> <built binary> [cop,...]
#   cops: default every cop of the crate (its cops.txt)
#   env: RUBOCOP: the RuboCop command (default `rubocop`), of the release the binary targets. It runs
#          in a copy of the project, so a relative Gemfile works, and loads the project's Ruby.
#        PATHS: what to inspect, separated by spaces, as the project's own lint command names it
#          (default `.`)
#        CRATE: the scaffolded crate (default: the nearest directory above the binary with a cops.txt)
#        OUT: scratch directory, kept (default a temporary one, kept only when something differs)
# RuboCop runs with the project's config as it is, and the binary with the crate's overlay/ on top.
# Prints a line per cop: who ran it (the binary, or RuboCop as its fallback, where equal output says
# nothing about a port), RuboCop's offense count, and the differences in each comparison. A cop
# without an offense is "not exercised": nothing was compared.
# Exit status: 0 no difference, 1 a difference, 2 the comparison did not run.
set -eu
[ $# = 2 ] || [ $# = 3 ] || { sed -n 's/^# usage: /usage: /p' "$0" >&2; exit 2; }
fail() { echo "parity: $*" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd -P)
project=$(cd "$1" && pwd -P)
[ -x "$2" ] || fail "no binary $2"
bin=$(cd "$(dirname "$2")" && pwd -P)/$(basename "$2")
crate=${CRATE:-$(dirname "$bin")}
while [ -z "${CRATE:-}" ] && [ ! -f "$crate/cops.txt" ] && [ "$crate" != / ]; do crate=$(dirname "$crate"); done
[ -f "$crate/cops.txt" ] || fail "no cops.txt above $bin: set CRATE to the scaffolded crate"
crate=$(cd "$crate" && pwd -P)
cops=${3:-$(paste -s -d , "$crate/cops.txt")}
[ -n "$cops" ] || fail "no cops"
rubocop=${RUBOCOP:-rubocop}
# shellcheck disable=SC2086 # a command with arguments
rubocop() { command $rubocop "$@"; }

if [ -n "${OUT:-}" ]; then
  mkdir -p "$OUT"
  [ -z "$(ls -A "$OUT")" ] || fail "OUT=$OUT is not empty"
  work=$(cd "$OUT" && pwd -P)
else
  work=$(cd "$(mktemp -d)" && pwd -P)
fi
mkdir "$work/rubocop" "$work/rbcop"

# Neither tool's environment may change what it reports, and nothing may come from a cache.
unset RUBOCOP_OPTS RBCOP_FALLBACK RBCOP_NO_RUBY
# RuboCop writes a correction that breaks the syntax; rbcop does too for this comparison only.
export RBCOP_TEST_KEEP_BROKEN=1

# Without what no cop reads and is large: the crate's build, when the crate is in the project.
case $crate in "$project"/*) build=./${crate#"$project"/}/target ;; *) build=./target ;; esac
for side in rubocop rbcop; do
  (cd "$project" && tar -cf - --exclude ./.git --exclude node_modules --exclude "$build" .) | (cd "$work/$side" && tar -xf -)
done
[ ! -d "$crate/overlay" ] || cp -R "$crate/overlay/." "$work/rbcop/"

theirs=$(cd "$work/rubocop" && rubocop --version | head -n 1) || fail "RuboCop does not run as '$rubocop' (set RUBOCOP)"
ours=$("$bin" --version | head -n 1)
[ "$theirs" = "$ours" ] || fail "'$rubocop' is RuboCop $theirs, and the binary matches $ours"

# The cops the binary runs itself are those it excludes from the RuboCop it starts, less those that
# RuboCop takes back (child.rb). It starts none when it runs everything.
cat > "$work/child" << EOF
#!/bin/sh
printf '%s\n' "\$@" > "$work/child.args"
PARITY_TAKEN="$work/child.taken" exec $rubocop --require "$here/child.rb" "\$@"
EOF
chmod +x "$work/child"

# run <rubocop|rbcop> <run name> <arguments>: the reports, stderr and status in $work/<run>.<side>.*
run() {
  side=$1 report=$work/$2.$1
  shift 2
  set -- --only "$cops" --cache false --format json --out "$report.json" --format emacs --out "$report.emacs" "$@"
  status=0
  if [ "$side" = rubocop ]; then
    (cd "$work/$side" && rubocop "$@" > "$report.out" 2> "$report.err") || status=$?
  else
    (cd "$work/$side" && RBCOP_RUBOCOP=$work/child "$bin" "$@" > "$report.out" 2> "$report.err") || status=$?
  fi
  echo "$status" > "$report.status"
}

# Each side has its own copy, so the two run at once.
both() {
  run rubocop "$@" &
  run rbcop "$@"
  wait
}

# shellcheck disable=SC2086 # paths, separated by spaces
both lint ${PATHS:-.}
# The files with an offense on either side, one per line, for the corrections.
ruby "$here/compare.rb" files "$work" > "$work/files" || fail "no report to compare (see $work/lint.*.err)"

if [ -s "$work/files" ]; then
  for mode in a A; do
    set --
    while IFS= read -r f; do
      cp "$project/$f" "$work/rubocop/$f"
      cp "$project/$f" "$work/rbcop/$f"
      set -- "$@" "$f"
    done < "$work/files"
    both "correct-$mode" "-$mode" "$@"
    while IFS= read -r f; do
      cmp -s "$work/rubocop/$f" "$work/rbcop/$f" || printf '%s\n' "$f"
    done < "$work/files" > "$work/correct-$mode.files"
    while IFS= read -r f; do
      diff -u "$work/rubocop/$f" "$work/rbcop/$f" || true
    done < "$work/correct-$mode.files" > "$work/correct-$mode.diff"
  done
fi

status=0
ruby "$here/compare.rb" report "$work" "$cops" || status=$?
if [ "$status" = 0 ] && [ -z "${OUT:-}" ]; then rm -rf "$work"; else echo "parity: reports in $work"; fi
exit "$status"
