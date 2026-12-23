#!/usr/bin/env bash
# Gives one target's packages their names in the version's release (the Build workflow):
# its SHA256SUMS and build-info.json get the target's name, the Mac's DMG and updater's
# bundle, the Windows installer and updater's package and the phone's APK get "unsigned-"
# in front (the release also gets their signed copies, under the names players see), and
# the debug information goes in
# symbols-<target>.tar.gz.
#   build/release-files.sh <target> <dir> [<symbols dir>]
set -euo pipefail

target="${1:?usage: build/release-files.sh <target> <dir> [<symbols dir>]}"
dir="${2:?usage: build/release-files.sh <target> <dir> [<symbols dir>]}"
symbols="${3:-}"
[[ "$target" =~ ^(linux-x64|linux-arm64|linux-flatpak-x64|windows-x64|windows-arm64|macos-arm64|macos-x64|android-arm64)$ ]] ||
  { echo "build/release-files.sh: not a target: $target" >&2; exit 2; }

cd "$dir"
mv SHA256SUMS "$target.SHA256SUMS"
[ ! -f build-info.json ] || mv build-info.json "$target.build-info.json"
case "$target" in
  macos-* | android-* | windows-*)
    for file in *.dmg *.app.tar.gz *.apk *.exe; do
      [ -f "$file" ] && mv "$file" "unsigned-$file"
    done
    sed -i.bak -E 's/  ([^ ]+\.(dmg|app\.tar\.gz|apk|exe))$/  unsigned-\1/' "$target.SHA256SUMS" && rm -f "$target.SHA256SUMS.bak"
    ;;
esac
cd - >/dev/null
if [ -n "$symbols" ]; then
  [ -d "$symbols" ] || { echo "build/release-files.sh: no symbols in $symbols" >&2; exit 1; }
  tar -czf "$dir/symbols-$target.tar.gz" -C "$symbols" .
fi
ls -l "$dir"
