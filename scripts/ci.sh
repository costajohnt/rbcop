#!/bin/sh
# CI, run locally, on the self-hosted runner, and (fast tier only) by .github/workflows/ci.yml.
#   fast tier, always: cargo fmt --check, clippy -D warnings, release build, cargo test
#   corpus tier, when RBCOP_CORPUS and RBCOP_ORACLE are both set: check-cops.sh all (every
#   implemented cop against the recorded oracles on the nine corpora) and check-cold.sh (the cold-cop
#   spec corpus; its -A half runs RuboCop live, see scripts/rubocop.sh), and check-plugins.sh (each
#   native plugin's cops against its own oracles, docs/plugins.md), and check-generated.sh (every
#   generated table and vendored gem config against its generator; needs $RUBOCOP's gem home on
#   ruby's path, see its header), check-cache.sh on mastodon (every formatter and -a/-A on a warm
#   result cache against --cache false, with the project's own config) and check-autocorrect-all.sh
#   (-A with every cop against live RuboCop) on the first 100 offending files of specs, rails and
#   discourse, and check-variants.sh (non-default cop options against live RuboCop)
# usage: scripts/ci.sh   or   RBCOP_CORPUS=... RBCOP_ORACLE=... RUBOCOP=... scripts/ci.sh
# Prints `ci: ok at <sha>` on success (`<sha>-dirty` with uncommitted changes, which that commit
# does not hold); any failure exits non-zero. The corpus tier refuses uncommitted changes, before
# and after: check-generated.sh rewrites a stale file, so a second run on the same checkout would
# pass a commit that fails. ALLOW_DIRTY=1 runs it on work in progress. --locked: a stale Cargo.lock fails here, as it
# fails the release build, instead of being rewritten.
set -eu
cd "$(dirname "$0")/.."
# Nothing to say outside a checkout (the CI host syncs some trees without .git).
committed() {
  [ -z "${ALLOW_DIRTY:-}" ] || return 0
  changes=$(git status --porcelain --untracked-files=no 2> /dev/null || true)
  [ -z "$changes" ] && return 0
  echo "ci: uncommitted changes, so this run would not test the commit (ALLOW_DIRTY=1 to run anyway):" >&2
  echo "$changes" >&2
  exit 1
}
if [ -n "${RBCOP_CORPUS:-}" ] && [ -n "${RBCOP_ORACLE:-}" ]; then committed; fi
cargo fmt --check
# --no-deps: rbcop only, not the vendored workspace members.
cargo clippy --release --locked --all-targets --no-deps -- -D warnings
cargo build --release --locked
cargo test --release --locked
if [ -n "${RBCOP_CORPUS:-}" ] && [ -n "${RBCOP_ORACLE:-}" ]; then
  scripts/check-cops.sh all
  scripts/check-cold.sh
  scripts/check-plugins.sh
  scripts/check-generated.sh
  # mastodon: a real app whose config (plugins included) runs without the RuboCop fallback; most
  # other corpora require gems the pinned gem home lacks, and specs takes over 40 minutes here.
  scripts/check-cache.sh "$RBCOP_CORPUS/mastodon"
  LIMIT=100 scripts/check-autocorrect-all.sh specs rails discourse
  scripts/check-variants.sh
  committed
else
  echo "ci: corpus tier skipped (set RBCOP_CORPUS and RBCOP_ORACLE to run it)"
fi
echo "ci: ok at $(git describe --always --dirty --abbrev=7)"
