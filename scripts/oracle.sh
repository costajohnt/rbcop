#!/bin/sh
# Record RuboCop's output on a corpus with EVERY cop enabled, for cop-by-cop comparison
# without re-running RuboCop (see scripts/check-cops.sh).
# usage: scripts/oracle.sh <corpus-dir> <out-file>   (RuboCop from $RUBOCOP, see scripts/rubocop.sh)
#   env: CONFIG (default config/all-cops.yml; config/all-cops-performance.yml for plugin oracles)
#        ONLY (cops or departments to record, default all; a plugin oracle needs only the cops
#        check-plugins.sh compares, and recording just those takes a fraction of the time)
# Exits 1 without an <out-file> when RuboCop did not get through every file. Where a cop is known to
# end RuboCop's run (config/oracle-aborts.tsv, by the corpus directory's name) the recording is made
# with that cop excluded on that file, and the pair goes to <out-file>.crashes.
set -eu
. "$(dirname "$0")/rubocop.sh"
dir=$(cd "$1" && pwd)
out=$2
cfg=${CONFIG:-$(cd "$(dirname "$0")/.." && pwd)/config/all-cops.yml}
fmt=$(cd "$(dirname "$0")" && pwd)/oracle_formatter.rb
# RuboCop rejects cache paths under a symlink (macOS /var), and --parallel then silently drops
# results, so keep the cache next to the output.
cache="$out.cache"
rm -rf "$cache"
cd "$dir"
# <out> is written last, from a complete run only: a rejected one leaves neither a part of a recording
# nor the previous one, which check-cops.sh would take for this run's.
rm -f "$out" "$out.crashes"
trap 'rm -rf "$cache" "$out.raw" "$out.run" "$out.aborts" "$out.config.yml"' EXIT

# The corpus's entries in config/oracle-aborts.tsv whose cop this config loads, as "cop<TAB>path" with
# the physical path RuboCop prints.
pairs=$(rubocop_aborts "$(basename "$dir")")
: > "$out.aborts"
if [ -n "$pairs" ]; then
  while IFS='	' read -r cop file; do
    [ -f "$file" ] || { echo "oracle: config/oracle-aborts.tsv lists $file, which is not in $dir" >&2; exit 1; }
    if rubocop_loads "$cop" -c "$cfg"; then printf '%s\t%s\n' "$cop" "$(pwd -P)/$file" >> "$out.aborts"; fi
  done <<EOF
$pairs
EOF
fi
if [ -s "$out.aborts" ]; then
  # Inherited by absolute path, and not named .rubocop*: relative paths in $cfg keep their meaning.
  case $cfg in /*) ;; *) cfg=$dir/$cfg ;; esac
  sort -u "$out.aborts" | awk -F'\t' -v q="'" -v cfg="$cfg" '
    function quoted(s) { gsub(q, q q, s); return q s q }
    BEGIN { print "inherit_from: " quoted(cfg) }
    $1 != cop { cop = $1; printf "%s:\n  inherit_mode:\n    merge:\n      - Exclude\n  Exclude:\n", cop }
    { print "    - " quoted($2) }' > "$out.config.yml"
  cfg=$out.config.yml
fi

rc=0
rm -f "$out.run"
export RBCOP_ORACLE_RUN="$out.run"
rubocop -c "$cfg" ${ONLY:+--only "$ONLY"} --cache true --cache-root "$cache" --parallel -r "$fmt" -f RuboCop::Formatter::RbcopOracleFormatter . > "$out.raw" 2> "$out.err" || rc=$?
# Offenses, cop errors and an exception that ended the run are all exit status 1, so the formatter's
# file count decides; 2 and above is always an error.
targets='?' inspected=0
if [ -f "$out.run" ]; then read -r targets inspected < "$out.run"; fi
exception=$(rubocop_exception "$out.err")
if [ "$rc" -gt 1 ] || [ -n "$exception" ] || [ "$targets" != "$inspected" ]; then
  {
    echo "oracle: RuboCop did not finish on $dir (exit status $rc, $inspected of $targets files reported), nothing recorded"
    # Without an uncaught exception: the last lines that are not a backtrace.
    echo "${exception:-$(grep -vE '^[[:space:]]*(from )?[^[:space:]]+:[0-9]+:in ' "$out.err" | tail -n 3)}"
    if [ -f "$out.run" ] && [ "$targets" != "$inspected" ]; then
      echo "begun but not reported, so one of these stopped it (first 10 of $(($(wc -l < "$out.run") - 1)), all at the end of $out.err):"
      sed -n '2,11s/^/  /p' "$out.run"
      sed '1s/.*/Files begun but not reported:/' "$out.run" >> "$out.err"
    fi
    echo "RuboCop's stderr: $out.err; a cop that ends the run on a file goes in config/oracle-aborts.tsv (docs/plugins.md)"
  } >&2
  exit 1
fi
LC_ALL=C sort -o "$out.raw" "$out.raw"
# Cops that crashed on a file report nothing there; check-cops.sh skips those (cop, file) pairs.
sed -n 's/^An error occurred while \([^ ]*\) cop was inspecting \(.*\):[0-9]*:[0-9]*\.$/\1	\2/p' "$out.err" | sort -u - "$out.aborts" > "$out.crashes"
mv "$out.raw" "$out"
echo "$(wc -l < "$out" | tr -d ' ') offenses recorded in $out"
echo "$(wc -l < "$out.crashes" | tr -d ' ') cop crashes recorded in $out.crashes"
if [ -s "$out.aborts" ]; then
  echo "$(wc -l < "$out.aborts" | tr -d ' ') of them from config/oracle-aborts.tsv: recorded without that cop on that file"
fi
