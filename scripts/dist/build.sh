#!/bin/sh
# Build release archives dist/rbcop-<version>-<target>.tar.gz (.zip for Windows targets, holding
# rbcop.exe), each with a .sha256 file.
# usage: scripts/dist/build.sh [target...]
#   Default targets: on macOS aarch64-apple-darwin and x86_64-apple-darwin; on Linux the four
#   x86_64/aarch64 gnu/musl targets.
# Linux targets build with cargo-zigbuild (needs `zig` and `cargo-zigbuild` on PATH); gnu targets
# link against glibc 2.17, so the binary runs on any glibc distribution from 2014 on.
# RBCOP_DIST: output directory (default dist).
set -eu
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=${RBCOP_DIST:-dist}
mkdir -p "$out"
if [ $# -eq 0 ]; then
  case "$(uname -s)" in
    Darwin) set -- aarch64-apple-darwin x86_64-apple-darwin ;;
    Linux) set -- x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-unknown-linux-musl aarch64-unknown-linux-musl ;;
    *) echo "build.sh: name the targets on $(uname -s)" >&2; exit 2 ;;
  esac
fi
if command -v sha256sum >/dev/null; then sum="sha256sum"; else sum="shasum -a 256"; fi
export CARGO_PROFILE_RELEASE_STRIP=symbols
# Fat LTO for release archives only: 4% less CPU than Cargo.toml's thin LTO, for about 60% longer
# builds, which gates and local builds should not pay (#781). codegen-units=1 measured no better.
export CARGO_PROFILE_RELEASE_LTO=fat
for target in "$@"; do
  case "$target" in
    *-linux-gnu)
      cargo zigbuild --release --locked --target "$target.2.17"
      # The documented floor (README, Install): no symbol needs a glibc newer than 2.17.
      newest=$(readelf --dyn-syms -W "target/$target/release/rbcop" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
      if [ "$(printf '%s\nGLIBC_2.17\n' "$newest" | sort -V | tail -1)" != GLIBC_2.17 ]; then
        echo "build.sh: $target needs $newest, above the glibc 2.17 floor" >&2
        exit 1
      fi
      ;;
    *-linux-musl) cargo zigbuild --release --locked --target "$target" ;;
    # On a Windows runner (Git Bash): MSVC toolchain, 7-Zip from the runner image.
    *-windows-msvc) cargo build --release --locked --target "$target" ;;
    *) cargo build --release --locked --target "$target" ;;
  esac
  name=rbcop-$version-$target
  stage=$(mktemp -d)
  mkdir -p "$stage/$name/licenses"
  case "$target" in *-windows-*) exe=rbcop.exe ext=zip ;; *) exe=rbcop ext=tar.gz ;; esac
  cp "target/$target/release/$exe" LICENSE README.md "$stage/$name/"
  cp config/LICENSE "$stage/$name/licenses/rubocop-LICENSE"
  cp vendor/ruby-prism/LICENSE.md "$stage/$name/licenses/prism-LICENSE.md"
  if [ "$ext" = zip ]; then
    dest=$(cd "$out" && pwd)/$name.zip
    rm -f "$dest"
    (cd "$stage" && 7z a -tzip "$dest" "$name" > /dev/null)
  else
    # No macOS extended attributes (com.apple.provenance) or ._ files in the archive.
    COPYFILE_DISABLE=1 tar --no-xattrs -C "$stage" -czf "$out/$name.tar.gz" "$name"
  fi
  rm -rf "$stage"
  (cd "$out" && $sum "$name.$ext" > "$name.$ext.sha256")
  echo "$out/$name.$ext"
done
