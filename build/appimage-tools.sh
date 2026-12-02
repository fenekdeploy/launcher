#!/usr/bin/env bash
# The tools Tauri's bundler downloads from GitHub to make the AppImage (tauri-bundler
# 2.10, src/bundle/linux/appimage/linuxdeploy.rs), put before the build in the folder
# it looks in (its ~/.cache/tauri, the argument): from GitHub first, then from
# mirror.lapi.sh's copy of the same release, each checked
# against the SHA-256 pinned here. The bundler downloads only a tool that is missing,
# so a GitHub that does not answer no longer fails the build. Bump the pins with the
# bundler's tool versions.
#
# runtime-x86_64 is the AppImage runtime linuxdeploy's appimage plugin would otherwise
# download from GitHub's "continuous" release at every build (a 504 there failed
# Package builds); build/debian12/run.sh hands it over in LDAI_RUNTIME_FILE. That
# release is rebuilt now and then: when the pin no longer matches GitHub's file, the
# mirror still has the copy pinned here (it keeps a release file forever); bump the
# pin to a newer runtime only with the same check as a library update.
set -euo pipefail

tools="${1:?name the folder of the bundler tools}"
mkdir -p "$tools"

arch="$(uname -m)"
# <file in the folder> <release download on github.com> <SHA-256>
case "$arch" in
  x86_64)
    pinned='
AppRun-x86_64 tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64 f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f
linuxdeploy-07333c6-x86_64.AppImage tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage 36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62
runtime-x86_64 AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
'
    ;;
  aarch64)
    pinned='
AppRun-aarch64 tauri-apps/binary-releases/releases/download/apprun-old/AppRun-aarch64 072f17c0895a85c490282fe5395c5007e5fc75da727e553b3b8fb680feb11578
linuxdeploy-07333c6-aarch64.AppImage tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-aarch64.AppImage 556ab80baa98e600aa80f0dcedfb70bca0e1ce7e9f147fb345be3fcc3e91b2b1
runtime-aarch64 AppImage/type2-runtime/releases/download/continuous/runtime-aarch64 9a72a744d221576c9347ec074243acc5c3c7568896b12714e0e82e9f0bf47900
'
    ;;
  *)
    echo "::error::unsupported architecture for AppImage tools: $arch" >&2
    exit 1
    ;;
esac

# The folder outlives the job (each runner keeps its own), so nothing in it is
# trusted from an earlier build: the bundler's own downloads (its plugins) go, and it
# fetches them again; a pinned tool stays only while it still matches its sum. A file
# damaged once (a cut-off download, a full disk) no longer fails every later build on
# that runner.
for file in "$tools"/* "$tools"/.[!.]*; do
  [ -e "$file" ] || continue
  name=$(basename "$file")
  sum=$(awk -v n="$name" '$1 == n { print $3 }' <<< "$pinned")
  if [ -z "$sum" ] || ! sha256sum -c --status <<< "$sum  $file"; then
    echo "Removing $name from the bundler's tools: fetched again"
    rm -rf "$file"
  fi
done

# GitHub's release file host answers 504 in bursts: curl tries a source 7 times, waiting
# 1, 2, 4 … 32 seconds between tries, before the next source.
while read -r name path sum; do
  [ -n "$name" ] || continue
  [ -e "$tools/$name" ] && continue
  for url in "https://github.com/$path" "https://mirror.lapi.sh/github.com/$path"; do
    if curl -fsSL --proto '=https' --connect-timeout 20 --retry 6 --max-time 300 \
      --max-filesize 104857600 -o "$tools/$name.part" "$url" &&
      sha256sum -c --status <<< "$sum  $tools/$name.part"; then
      chmod 755 "$tools/$name.part"
      mv "$tools/$name.part" "$tools/$name"
      break
    fi
    rm -f "$tools/$name.part"
    echo "$name did not download from that source: trying the next"
  done
  if [ ! -e "$tools/$name" ]; then
    echo "::error::$name did not download from GitHub or the mirror"
    exit 1
  fi
done <<< "$pinned"
