#!/bin/sh
# Starts a port of a project's own Ruby cops to Rust (docs/porting-custom-cops.md): reads the
# project's .rubocop.yml with RuboCop itself, finds the local Ruby files its `require:` entries load,
# and writes a crate whose binary already gives RuboCop's output, because every cop is a stub that
# RuboCop runs.
# usage: scripts/port-custom-cops/scaffold.sh <project dir> <out crate dir>
#   env: RUBOCOP: the RuboCop command that loads the project's config (default `rubocop`; for
#        example "bundle exec rubocop"). It runs in the project, and loads the project's Ruby.
#        RBCOP_PATH: depend on rbcop by this path, not on the crates.io release of this checkout.
# Writes, in the crate:
#   Cargo.toml, src/main.rs      the binary and its Plugin
#   src/<department>_<cop>.rs    a stub per cop, naming the Ruby source
#   default.yml                  the cops' default config
#   rubocop_plugin.rb            the same plugin for RuboCop: it requires the project's Ruby files
#   overlay/                     the project's config files, edited to load the plugin
#   cops.txt                     the cops, for parity.sh
# The project itself is not changed.
set -eu
[ $# = 2 ] || { sed -n 's/^# usage: /usage: /p' "$0" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd -P)
root=$(cd "$here/../.." && pwd -P)
project=$(cd "$1" && pwd -P)
[ -f "$project/.rubocop.yml" ] || { echo "scaffold: no .rubocop.yml in $project" >&2; exit 1; }
if [ -e "$2" ] && [ -n "$(ls -A "$2")" ]; then
  echo "scaffold: $2 exists and is not empty" >&2
  exit 1
fi
mkdir -p "$2"
PORT_OUT=$(cd "$2" && pwd -P)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
PORT_DEP="\"=$version\""
[ -z "${RBCOP_PATH:-}" ] || PORT_DEP="{ path = \"$(cd "$RBCOP_PATH" && pwd -P)\" }"
PORT_MIMALLOC=$(sed -n 's/^mimalloc = { version = "\([^"]*\)".*/\1/p' "$root/Cargo.toml")
PORT_RBCOP=$root
export PORT_OUT PORT_DEP PORT_MIMALLOC PORT_RBCOP
cd "$project"
# --show-cops loads the config as a run does, and inspects no file.
# shellcheck disable=SC2086 # a command with arguments
${RUBOCOP:-rubocop} --require "$here/scaffold.rb" --show-cops Lint/Syntax > /dev/null
[ -f "$PORT_OUT/src/main.rs" ] || { echo "scaffold: RuboCop wrote no crate" >&2; exit 1; }
