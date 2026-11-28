#!/usr/bin/env bash
# The launcher's Linux packages, the .deb and the AppImage, into <out> with their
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

# --verbose: when linuxdeploy fails, its own output says why.
npx tauri build --ci --verbose --bundles deb,appimage -- --locked

node scripts/package-metadata.mjs --target linux-x64 --out "$out" \
  --signing "unsigned (Linux packages are not signed)" \
  "$release"/bundle/deb/*.deb "$release"/bundle/appimage/*.AppImage
