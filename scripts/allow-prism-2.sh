#!/bin/sh
# Let the installed rbi gem load beside Prism 2. rbi 0.5.0, the newest release, declares
# `prism ~> 1.0`, so RuboCop cannot load rubocop-sorbet (which needs rbi) on the Prism 2.3.0 the
# recordings use (Shopify's rbi pull request 698). Edits the requirement in the gem home's own
# specification; drop this script once rbi accepts Prism 2.
# usage: scripts/allow-prism-2.sh   (the gem home is `gem env gemdir`)
set -eu
spec=$(gem env gemdir)/specifications/rbi-0.5.0.gemspec
[ -f "$spec" ] || { echo "$0: no $spec" >&2; exit 1; }
sed '/<prism>/s/"~> 1\.0"/">= 1.0"/' "$spec" > "$spec.new"
mv "$spec.new" "$spec"
grep -q '<prism>.*">= 1\.0"' "$spec" || { echo "$0: $spec has another prism requirement" >&2; exit 1; }
