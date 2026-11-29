#!/usr/bin/env bash
# The launcher's Windows packages into <out> with their SHA256SUMS and build-info.json:
# the NSIS package with our uninstaller inside (the updater installs it), named
# Fenek-Launcher_<version>_Windows-<x64|ARM>-update.exe, and our installer around it
# (what a player downloads), Fenek-Launcher_<version>_Windows-<x64|ARM>.exe. One implementation for both builds:
# the public repository's Build workflow and the development repository's Package and
# CI. Run it in Git Bash from the repository's root, with the pinned Rust and Node and
# `npm ci` done.
#   build/windows.sh <windows-x64|windows-arm64> <out>
# With LAUNCHER_SYMBOLS set, the launcher and its PDB go there (scripts/split-symbols.mjs).
set -euo pipefail

target="${1:?usage: build/windows.sh <windows-x64|windows-arm64> <out>}"
out="${2:?usage: build/windows.sh <windows-x64|windows-arm64> <out>}"
[[ "$target" =~ ^windows-(x64|arm64)$ ]] || { echo "build/windows.sh: not a Windows target: $target" >&2; exit 2; }
# One build folder for the launcher and crates/setup, as a Windows path for Cargo.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$(cygpath -m "$PWD/src-tauri/target")}"
release="$CARGO_TARGET_DIR/release"
[ -z "${LAUNCHER_SYMBOLS:-}" ] || export LAUNCHER_SYMBOLS_FROM="${LAUNCHER_SYMBOLS_FROM:-$release}"

# Both the uninstaller and the installer carry the C runtime inside (crt-static): a clean
# Windows has no vcruntime140.dll, and Windows 8.1 may lack the universal C runtime, so
# either would fail to start before its window.
static() { RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static" "$@"; }

# Our uninstaller (crates/setup without the package inside): the NSIS package puts it
# beside the launcher and points the app list at it (src-tauri/nsis/hooks.nsh).
SETUP_PAYLOAD= SETUP_INSTALLED_BYTES= \
  static cargo build --release --locked --manifest-path crates/setup/Cargo.toml
cp "$release/launcher-installer.exe" src-tauri/nsis/launcher-uninstall.exe

# A build that died while writing a kept Rust build folder can leave broken crate files
# behind, and every later build there stops on them ("found invalid metadata files").
# Then the release half of the folder is built again from nothing, once; any other
# failure stands.
log=$(mktemp)
set +e
npx tauri build --ci --bundles nsis -- --locked 2>&1 | tee "$log"
status=${PIPESTATUS[0]}
set -e
if [ "$status" -ne 0 ] && grep -q "found invalid metadata files" "$log"; then
  echo "The Rust build folder held broken files: building its release part again" >&2
  rm -rf "$release"
  npx tauri build --ci --bundles nsis -- --locked
elif [ "$status" -ne 0 ]; then
  rm -f "$log"
  exit "$status"
fi
rm -f "$log"

# Our own installer around the NSIS package: the package stays as it is for the updater.
shopt -s nullglob
packages=("$release"/bundle/nsis/*-setup.exe)
[ ${#packages[@]} -eq 1 ] || { echo "build/windows.sh: expected one NSIS package, found ${#packages[@]}" >&2; exit 1; }
# The launcher's size, for the share of files copied on the progress bar.
SETUP_INSTALLED_BYTES=$(stat -c %s "$release/launcher.exe") SETUP_PAYLOAD="${packages[0]}" \
  static cargo build --release --locked --manifest-path crates/setup/Cargo.toml

# The names players and the release see: the installer they download, and the updater's
# package beside it, which Tauri names "<product>_<version>_<arch>-setup.exe".
version=$(node -p "require('./src-tauri/tauri.conf.json').version ?? require('./package.json').version")
arch=x64
[ "$target" = windows-x64 ] || arch=ARM
named="$release/bundle/named"
rm -rf "$named" && mkdir -p "$named"
installer="$named/Fenek-Launcher_${version}_Windows-$arch.exe"
update="$named/Fenek-Launcher_${version}_Windows-$arch-update.exe"
cp "$release/launcher-installer.exe" "$installer"
cp "${packages[0]}" "$update"

node scripts/package-metadata.mjs --target "$target" --out "$out" \
  --signing "unsigned (no code-signing certificate configured)" "$update" "$installer"
