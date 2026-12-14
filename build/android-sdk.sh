#!/usr/bin/env bash
# The Android SDK and NDK for the Android build, pinned. Our runners keep
# their folders between jobs, so the tools stay in
# ~/.cache/android-sdk and are downloaded once; every download is checked against
# the SHA-256 below before it is unpacked. Nothing here is secret.
# Writes ANDROID_HOME, ANDROID_SDK_ROOT and NDK_HOME to $GITHUB_ENV.
set -euo pipefail

# Google's command-line tools and NDK r28c. The SHA-1 Google lists in
# https://dl.google.com/android/repository/repository2-3.xml matched these files
# when the SHA-256 was taken (2026-11-07).
TOOLS_BUILD=16111833
TOOLS_ZIP=commandlinetools-linux-${TOOLS_BUILD}_latest.zip
TOOLS_SHA256=0877a1d048fe4a24efe2eff536ca4223f7adeb58648bb81909d33c446918cfa8
NDK_VERSION=r28c
NDK_ZIP=android-ndk-${NDK_VERSION}-linux.zip
NDK_SHA256=dfb20d396df28ca02a8c708314b814a4d961dc9074f9a161932746f815aa552f
# What the Android project builds against (src-tauri/gen/android/app/build.gradle.kts).
PACKAGES=("platforms;android-37" "build-tools;36.0.0" "platform-tools")

root="$HOME/.cache/android-sdk"
sdk="$root/sdk"
mkdir -p "$root"
# The runners of one machine share this home: one job at a time checks and installs, from
# the stamps through sdkmanager, so a job never removes a folder another is filling. Each
# tool sits in a folder of its own version, so a new pin never removes one in use.
exec 9> "$root/.lock"
flock 9
tools="$sdk/cmdline-tools/$TOOLS_BUILD"

fetch() { # <zip> <sha256> <into>
  local zip="$1" sum="$2" into="$3" tmp
  tmp=$(mktemp -d "$root/download.XXXXXX")
  curl -sSfL --retry 4 -o "$tmp/$zip" "https://dl.google.com/android/repository/$zip"
  echo "$sum  $tmp/$zip" | sha256sum -c --quiet
  unzip -q "$tmp/$zip" -d "$tmp/out"
  rm -rf "$into"
  mkdir -p "$(dirname "$into")"
  mv "$tmp/out/"* "$into"
  rm -rf "$tmp"
}

if [ "$(cat "$tools/.sum" 2>/dev/null)" != "$TOOLS_SHA256" ]; then
  fetch "$TOOLS_ZIP" "$TOOLS_SHA256" "$tools"
  echo "$TOOLS_SHA256" > "$tools/.sum"
fi
if [ "$(cat "$root/ndk-$NDK_VERSION/.sum" 2>/dev/null)" != "$NDK_SHA256" ]; then
  fetch "$NDK_ZIP" "$NDK_SHA256" "$root/ndk-$NDK_VERSION"
  echo "$NDK_SHA256" > "$root/ndk-$NDK_VERSION/.sum"
fi

# sdkmanager checks each package against Google's list before it installs it.
sdkmanager="$tools/bin/sdkmanager"
# Newer tools accept the licences on their own and close standard input early;
# yes then fails on the closed pipe (the runner ignores SIGPIPE), which is fine.
{ yes 2>/dev/null || true; } | "$sdkmanager" --sdk_root="$sdk" --licenses > /dev/null
"$sdkmanager" --sdk_root="$sdk" "${PACKAGES[@]}" > /dev/null

# GitHub's runners set ANDROID_SDK_ROOT to their own SDK, and Gradle refuses to
# build when the two point to different places, so both name this one.
{
  echo "ANDROID_HOME=$sdk"
  echo "ANDROID_SDK_ROOT=$sdk"
  echo "NDK_HOME=$root/ndk-$NDK_VERSION"
} >> "${GITHUB_ENV:-/dev/null}"
exec 9>&-
echo "Android SDK and NDK $NDK_VERSION ready"
