#!/usr/bin/env bash
# Builds the Fenek Launcher Flatpak bundle and validates its AppStream metainfo.
# Usage: build/flatpak/build.sh <out>
#
# Requires flatpak, flatpak-builder, and the org.gnome.Platform / org.gnome.Sdk 47
# runtimes plus the rust-stable and node22 SDK extensions.
set -euo pipefail

out="${1:?usage: build/flatpak/build.sh <out>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
manifest="$root/build/flatpak/to.fenek.launcher.yml"
metainfo="$root/src-tauri/linux/to.fenek.launcher.metainfo.xml"
app_id="to.fenek.launcher"

if command -v appstreamcli >/dev/null 2>&1; then
  appstreamcli validate --pedantic --no-net "$metainfo"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

flatpak-builder --force-clean --repo="$work/repo" "$work/build" "$manifest"

mkdir -p "$out"
version="$(node -e "console.log(JSON.parse(require('fs').readFileSync('$root/package.json','utf8')).version)")"
bundle="$out/Fenek-Launcher_${version}_x86_64.flatpak"
flatpak build-bundle "$work/repo" "$bundle" "$app_id"
(cd "$out" && sha256sum "$(basename "$bundle")" > SHA256SUMS)
cat "$out/SHA256SUMS"
