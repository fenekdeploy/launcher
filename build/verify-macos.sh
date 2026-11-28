#!/usr/bin/env bash
# Compares the signed Mac launcher players download with the unsigned one the public
# Build workflow made (VERIFY.md): with every signature taken off both, the apps must be
# the same, file for file. Run it on a Mac:
#   bash build/verify-macos.sh <signed .dmg> <unsigned .dmg>
# It changes neither file: it works on copies in a temporary folder.
set -euo pipefail

signed="${1:?usage: verify-macos.sh <signed .dmg> <unsigned .dmg>}"
unsigned="${2:?usage: verify-macos.sh <signed .dmg> <unsigned .dmg>}"
app='Fenek Launcher.app'
work=$(mktemp -d)
mounts=()
cleanup() {
  for m in "${mounts[@]:-}"; do [ -n "$m" ] && hdiutil detach "$m" -quiet 2>/dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT

take() { # <dmg> <name>: the app out of the DMG, without signatures
  local dmg=$1 name=$2 mount="$work/mount-$2"
  mkdir -p "$mount"
  hdiutil attach "$dmg" -nobrowse -noautoopen -readonly -mountpoint "$mount" -quiet
  mounts+=("$mount")
  ditto "$mount/$app" "$work/$name/$app"
  hdiutil detach "$mount" -quiet
  # The signatures' own files: the bundle's seal and the notarization ticket.
  find "$work/$name/$app" -name _CodeSignature -type d -prune -exec rm -rf {} +
  rm -f "$work/$name/$app/Contents/CodeResources"
  # Every program and library: its signature taken off.
  while IFS= read -r -d '' file; do
    if [[ "$(file -b "$file")" == Mach-O* ]]; then
      codesign --remove-signature "$file"
    fi
  done < <(find "$work/$name/$app" -type f -print0)
}

take "$signed" signed
take "$unsigned" unsigned
if diff -r "$work/signed/$app" "$work/unsigned/$app"; then
  echo "Same: the signed app is the public build with a signature."
else
  echo "Different: the signed app is not the public build." >&2
  exit 1
fi
