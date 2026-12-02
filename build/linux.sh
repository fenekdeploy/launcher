#!/usr/bin/env bash
# The launcher's Linux packages (.deb, .rpm, and AppImage) into <out> with their
# SHA256SUMS and build-info.json. One implementation for both builds: the public
# repository's Build workflow and the development repository's Package workflow. Run it
# from the repository's root on Debian 12, the oldest qualified glibc and WebKitGTK
# (packages built there also run on newer systems, not the other way round), with the
# build tools, the pinned Rust and Node, and `npm ci` done.
#   build/linux.sh <out>
# With LAUNCHER_SYMBOLS set, the debug information goes there (scripts/split-symbols.mjs).
set -euo pipefail

out="${1:?usage: build/linux.sh <out>}"
release="${CARGO_TARGET_DIR:-src-tauri/target}/release"
[ -z "${LAUNCHER_SYMBOLS:-}" ] || export LAUNCHER_SYMBOLS_FROM="${LAUNCHER_SYMBOLS_FROM:-$release}"

case "$(uname -m)" in
  x86_64) target=linux-x64 ;;
  aarch64) target=linux-arm64 ;;
  *) echo "unsupported Linux architecture: $(uname -m)" >&2; exit 1 ;;
esac

# --verbose: when linuxdeploy fails, its own output says why.
npx tauri build --ci --verbose --bundles deb,rpm,appimage -- --locked

node scripts/package-metadata.mjs --target "$target" --out "$out" \
  --signing "unsigned (Linux packages are not signed)" \
  "$release"/bundle/deb/*.deb "$release"/bundle/rpm/*.rpm "$release"/bundle/appimage/*.AppImage
