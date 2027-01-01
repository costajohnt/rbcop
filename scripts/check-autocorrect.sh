#!/bin/sh
# Autocorrect gate: copy corpus files that have offenses for the given cops (per the oracles),
# run `rubocop -A` on one copy and `rbcop -A` on another, then diff the rewritten files and the
# reported offenses (with [Corrected] tags).
# usage: scripts/check-autocorrect.sh Cop1/Name[,Cop2/Name...] [corpus...]
#   env: RBCOP_CORPUS, RBCOP_ORACLE (as for check-cops.sh); MODE=-A (default) or -a;
#        LIMIT=n files per corpus (default all); OUT=scratch dir (default $TMPDIR/rbcop-autocorrect-<worktree name>, so parallel worktrees never share it)
#        ALLOW_EMPTY_ORACLE=1: pass though no corpus has a file to correct
# Corpus files are only parsed, never executed. Exit 0 only if everything matches and something was compared.
set -eu
. "$(dirname "$0")/rubocop.sh"
cops=$1
shift
corpora=${*:-specs rails discourse}
root=$(cd "$(dirname "$0")/.." && pwd)
. "$root/scripts/rbcop.sh"
[ -n "$cops" ] || { echo "check-autocorrect: empty cop list" >&2; exit 1; }
corpus_root=${RBCOP_CORPUS:?set RBCOP_CORPUS to the corpus directory}
oracle_root=${RBCOP_ORACLE:?set RBCOP_ORACLE to the oracle directory}
mode=${MODE:--A}
# CONFIG: run both tools with that config (e.g. config/plugin-performance.yml, with its plugin oracles) instead of the defaults.
cfg_args=--force-default-config
[ -n "${CONFIG:-}" ] && cfg_args="--config $CONFIG"
out=${OUT:-${TMPDIR:-/tmp}/rbcop-autocorrect-$(basename "$root")}
pattern=": [CWEFRI]: (\[Correctable\] )?($(echo "$cops" | tr , '|')): "
# RuboCop rejects --only with Lint/RedundantCopDisableDirective (options.rb validate_compatibility)
# and never runs it under --only (runner.rb check_for_redundant_disables?), so a list containing it
# runs both tools without --only: every cop corrects, as in a real -A run, and the report then
# contains every cop's offenses.
only="--only $cops"
case ",$cops," in *,Lint/RedundantCopDisableDirective,*) only= ;; esac

status=0
compared=0
for c in $corpora; do
  [ -f "$oracle_root/$c.txt" ] || { echo "check-autocorrect: oracle $oracle_root/$c.txt is missing" >&2; exit 1; }
  dir=$out/$c
  rm -rf "$dir"
  mkdir -p "$dir/rubocop" "$dir/rbcop"
  # Files with at least one offense for these cops, relative to the corpus.
  grep -E "$pattern" "$oracle_root/$c.txt" | sed -E 's/:[0-9]+:[0-9]+(:[0-9]+:[0-9]+)?: .*//' | sort -u \
    | sed "s|^$corpus_root/$c/||" | head -n "${LIMIT:-1000000}" > "$dir/files.all"
  # Files on which RuboCop itself crashes under -A (scripts/autocorrect-skip.txt).
  sed -n "s|^$c/||p" "$root/scripts/autocorrect-skip.txt" > "$dir/skip"
  # And those where a cop that runs here ends RuboCop's run, with or without -A (config/oracle-aborts.tsv).
  rubocop_aborts "$c" > "$dir/aborts"
  while IFS='	' read -r cop f; do
    case ",$cops," in
      *",$cop,"*) echo "$f" ;;
      *) if [ -z "$only" ] && rubocop_loads "$cop" $cfg_args; then echo "$f"; fi ;;
    esac
  done < "$dir/aborts" >> "$dir/skip"
  grep -vxF -f "$dir/skip" "$dir/files.all" > "$dir/files" || true
  # Keep the corpus's target Ruby (TargetRuby reads these at its root; a root gemspec's
  # required_ruby_version takes precedence over .ruby-version, so it must come along too).
  for v in .ruby-version .tool-versions mise.toml Gemfile.lock gems.locked; do
    if [ -f "$corpus_root/$c/$v" ]; then
      cp "$corpus_root/$c/$v" "$dir/rubocop/$v"
      cp "$corpus_root/$c/$v" "$dir/rbcop/$v"
    fi
  done
  for g in "$corpus_root/$c"/*.gemspec; do
    if [ -f "$g" ]; then
      cp "$g" "$dir/rubocop/"
      cp "$g" "$dir/rbcop/"
    fi
  done
  (cd "$corpus_root/$c" && while IFS= read -r f; do
    for side in rubocop rbcop; do
      mkdir -p "$dir/$side/$(dirname "$f")"
      cp "$f" "$dir/$side/$f"
    done
  done) < "$dir/files"
  rc=0
  (cd "$dir/rubocop" && rubocop "$mode" $only $cfg_args \
    --cache false --format emacs . > ../rubocop.out 2> ../rubocop.err) || rc=$?
  rb=0
  (cd "$dir/rbcop" && "$bin" "$mode" $only $cfg_args --format emacs . > ../rbcop.out 2> ../rbcop.err) || rb=$?
  # 1 is "offenses remain"; 2 and above is an error (a bad CONFIG, an unknown cop, a crash). Both
  # failing alike would otherwise compare as a match.
  if [ "$rc" -ge 2 ] || [ "$rb" -ge 2 ]; then
    echo "check-autocorrect: $c: rubocop exited $rc, rbcop $rb (see $dir/{rubocop,rbcop}.err)" >&2
    status=1
    continue
  fi
  # An exception RuboCop does not rescue is status 1 too, with the files after it left alone.
  exception=$(rubocop_exception "$dir/rubocop.err")
  if [ -n "$exception" ]; then
    echo "check-autocorrect: $c: RuboCop's run ended early (see $dir/rubocop.err): $exception" >&2
    status=1
    continue
  fi
  # Both tools print physical paths (getcwd), e.g. /private/var on macOS.
  phys=$(cd "$dir" && pwd -P)
  sed "s|^$phys/rubocop/||; s|^$dir/rubocop/||" "$dir/rubocop.out" | LC_ALL=C sort > "$dir/rubocop.norm"
  sed "s|^$phys/rbcop/||; s|^$dir/rbcop/||" "$dir/rbcop.out" | LC_ALL=C sort > "$dir/rbcop.norm"
  diff "$dir/rubocop.norm" "$dir/rbcop.norm" > "$dir/report.diff" || true
  diff -r "$dir/rubocop" "$dir/rbcop" > "$dir/files.diff" || true
  files=$(wc -l < "$dir/files" | tr -d ' ')
  compared=$((compared + files))
  rd=$(grep -c '^[<>]' "$dir/report.diff" || true)
  # diff -r reports a file only one side has as "Only in" and NUL-containing files as "Binary
  # files ... differ", neither with a "diff " header: count all three, one line per file.
  fd=$(grep -cE '^(diff |Only in |Binary files )' "$dir/files.diff" || true)
  printf '%-10s files %5s  offenses %6s  report diff %4s  files differing %4s\n' \
    "$c" "$files" "$(wc -l < "$dir/rubocop.norm" | tr -d ' ')" "$rd" "$fd"
  if [ "$rd" != 0 ] || [ "$fd" != 0 ]; then status=1; fi
done
if [ "$compared" = 0 ] && [ $status = 0 ] && [ -z "${ALLOW_EMPTY_ORACLE:-}" ]; then
  echo "check-autocorrect: no corpus has a file to correct: nothing was compared" >&2
  exit 1
fi
[ $status = 0 ] && echo "autocorrect matches" || echo "diffs in $out/<corpus>/{report,files}.diff (< rubocop, > rbcop)"
exit $status
