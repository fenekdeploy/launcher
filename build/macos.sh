#!/usr/bin/env bash
# The launcher's Mac packages into <out>, unsigned: the DMG players download, with its
# SHA256SUMS and build-info.json, and the updater's bundle (the .app the updater puts in
# place). They are signed with the owner's Developer ID and notarized afterwards, in the
# development repository only (VERIFY.md says how to compare the two). One
# implementation for both builds: the public repository's Build workflow and the
# development repository's Package. Run it from the repository's root on a Mac, with the
# pinned Rust (and the target's standard library) and Node, and `npm ci` done.
#   build/macos.sh <macos-arm64|macos-x64> <out>
# With LAUNCHER_SYMBOLS set, the debug information goes there (scripts/split-symbols.mjs).
# Prints DMG_LAYOUT=finder or none: whether Finder laid out the DMG's window.
set -euo pipefail

name="${1:?usage: build/macos.sh <macos-arm64|macos-x64> <out>}"
out="${2:?usage: build/macos.sh <macos-arm64|macos-x64> <out>}"
case "$name" in
  macos-arm64) target=aarch64-apple-darwin ;;
  macos-x64) target=x86_64-apple-darwin ;;
  *) echo "build/macos.sh: not a Mac target: $name" >&2; exit 2 ;;
esac
release="${CARGO_TARGET_DIR:-src-tauri/target}/$target/release"
if [ -n "${LAUNCHER_SYMBOLS:-}" ]; then
  export LAUNCHER_SYMBOLS_FROM="${LAUNCHER_SYMBOLS_FROM:-$release}"
  # The objects keep the debug information; scripts/split-symbols.mjs makes the dSYM the
  # symbols are kept from with dsymutil.
  export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none
  export CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=unpacked
fi

# Finder lays out the DMG window (background, the two icons' places): tauri skips that
# on CI unless told otherwise, and Finder does it only where the build may drive it.
# When Finder fails, the same app goes into a plain DMG.
log=$(mktemp)
set +e
TAURI_BUNDLER_DMG_IGNORE_CI=true npx tauri build --ci --target "$target" --bundles app,dmg -- --locked 2>&1 | tee "$log"
status=${PIPESTATUS[0]}
set -e
if [ "$status" = 0 ]; then
  layout=finder
elif grep -q 'error running bundle_dmg.sh' "$log"; then
  echo "Finder did not lay out the DMG window; this DMG has no background" >&2
  # The first build already kept the symbols and stripped the launcher: a second split
  # would find none and stop the build.
  LAUNCHER_SYMBOLS= LAUNCHER_SYMBOLS_FROM= TAURI_BUNDLER_DMG_IGNORE_CI=false \
    npx tauri bundle --ci --target "$target" --bundles app,dmg
  layout=none
else
  rm -f "$log"
  exit "$status"
fi
rm -f "$log"

# No AppleDouble `._` entries or extended attributes in the updater's archive: the
# updater would unpack them as files into the signed bundle.
xattr -cr "$release/bundle/macos/Fenek Launcher.app"
COPYFILE_DISABLE=1 tar --no-xattrs -czf "$release/bundle/Fenek-Launcher-$name.app.tar.gz" \
  -C "$release/bundle/macos" "Fenek Launcher.app"
# Both in SHA256SUMS: the release's unsigned updater bundle is one of the build's files,
# so a site file under its name is refused (the public Signed files workflow).
node scripts/package-metadata.mjs --target "$name" --out "$out" \
  --signing "unsigned (signed with the owner's Developer ID only in the release)" \
  "$release"/bundle/dmg/*.dmg "$release/bundle/Fenek-Launcher-$name.app.tar.gz"
echo "DMG_LAYOUT=$layout"
