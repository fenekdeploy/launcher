#!/usr/bin/env bash
# Generates offline Cargo and npm source manifests (cargo-sources.json and
# node-sources.json) for a Flathub submission PR.
# Usage: build/flatpak/generate-sources.sh [out-dir]
#
# Requires:
#   - flatpak-cargo-generator (from flatpak-builder-tools/cargo)
#   - flatpak-node-generator (from flatpak-builder-tools/node)
#
# After running, copy build/flatpak/to.fenek.launcher.yml together with the
# generated cargo-sources.json and node-sources.json into your Flathub fork,
# replace the local `type: dir` source with the pinned release tag archive,
# and append `cargo-sources.json` and `node-sources.json` to `sources:`.
set -euo pipefail

out="${1:-build/flatpak}"
root="$(cd "$(dirname "$0")/../.." && pwd)"

for tool in flatpak-cargo-generator flatpak-node-generator; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "missing $tool (install from https://github.com/flatpak/flatpak-builder-tools)" >&2
    exit 1
  fi
done

mkdir -p "$out"
flatpak-cargo-generator "$root/src-tauri/Cargo.lock" -o "$out/cargo-sources.json"
flatpak-node-generator npm "$root/package-lock.json" -o "$out/node-sources.json"

echo "Wrote $out/cargo-sources.json and $out/node-sources.json"
