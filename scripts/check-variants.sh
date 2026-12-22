#!/bin/sh
# Option gate: rbcop against live RuboCop with every cop on and non-default options
# (scripts/fuzz/config.rb, variants 0 to 3), on the construct matrices (scripts/fuzz/matrix.rb).
# usage: RUBOCOP=... scripts/check-variants.sh   (about 3 minutes on 4 cores)
# env: VARIANTS (default "0 1 2 3"); OUT (scratch dir, default a temporary one, removed on success)
# Exit 0 only if every variant matches. Differences are in $OUT/<k>/all.diff.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/rubocop.sh"
. "$here/rbcop.sh"
export RUBOCOP="$rubocop_cmd"
out=${OUT:-$(mktemp -d "${TMPDIR:-/tmp}/rbcop-variants.XXXXXX")}
status=0
for k in ${VARIANTS:-0 1 2 3}; do
  rm -rf "${out:?}/$k" "$out/$k.cache"
  ruby "$here/fuzz/matrix.rb" "$out/$k" > /dev/null
  ruby "$here/fuzz/config.rb" "$k" > "$out/$k.yml"
  echo "variant $k"
  ruby "$here/fuzz/run.rb" "$out/$k" --no-default --no-timing --config="$out/$k.yml"
  if grep -q . "$out/$k/all.diff" || grep -q ' rbcop: ' "$out/$k/errors.txt"; then status=1; fi
done
if [ "$status" = 0 ]; then
  [ -n "${OUT:-}" ] || rm -rf "$out"
  echo "all variants match"
else
  echo "differences in $out/<variant>/all.diff (< rubocop, > rbcop) and errors.txt"
fi
exit "$status"
