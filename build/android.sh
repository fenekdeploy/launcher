#!/usr/bin/env bash
# The launcher's release APK for phones (arm64) into <out>,
# Fenek-Launcher_<version>_Android.apk, built and zip-aligned but unsigned: it is signed
# with the release key afterwards, in the development repository only, and VERIFY.md says
# how to compare the two (apksigcopier). The public repository's Build workflow runs it. Run it from the repository's root on Linux x86-64
# with ANDROID_HOME and NDK_HOME (build/android-sdk.sh), Java 21 (Gradle and
# android/game/build.sh), the pinned Rust and Node, and `npm ci` done.
#   build/android.sh <jre-25-android-arm64.tar.xz> <engine-android-arm64.tar.xz> <out>
# The two archives come from android/jre/build.sh and android/engine/build.sh.
set -euo pipefail

usage="usage: build/android.sh <jre archive> <engine archive> <out>"
jre="${1:?$usage}"
engine="${2:?$usage}"
out="${3:?$usage}"
: "${ANDROID_HOME:?ANDROID_HOME is not set (build/android-sdk.sh)}"
: "${NDK_HOME:?NDK_HOME is not set (build/android-sdk.sh)}"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' src-tauri/Cargo.toml | head -1)

# The game's part of the APK: the game host, the engine's libraries and assets/game.
android/game/build.sh "$jre" "$engine" src-tauri/gen/android/app/src/main

# gradle-9.6.1-wrapper.jar, as https://services.gradle.org/distributions/ lists it; the
# wrapper then checks the Gradle it downloads (distributionSha256Sum in
# gradle-wrapper.properties).
echo "497c8c2a7e5031f6aa847f88104aa80a93532ec32ee17bdb8d1d2f67a194a9c7  src-tauri/gen/android/gradle/wrapper/gradle-wrapper.jar" |
  sha256sum -c --quiet

rustup target add aarch64-linux-android
# Android's per-user files (the debug key among them) in a temporary folder.
ANDROID_USER_HOME="${ANDROID_USER_HOME:-$(mktemp -d)}" GRADLE_OPTS="${GRADLE_OPTS:--Dorg.gradle.daemon=false}" \
  npx tauri android build --apk --target aarch64 --ci

unsigned=$(find src-tauri/gen/android/app/build/outputs/apk -name '*-release-unsigned.apk' | head -n 1)
[ -n "$unsigned" ] && [ -s "$unsigned" ] || { echo "build/android.sh: no unsigned release APK" >&2; exit 1; }
mkdir -p "$out"
apk="$out/Fenek-Launcher_${version}_Android.apk"
# Aligned as the signed APK must be (16 KB pages for its libraries); signing keeps this.
"$ANDROID_HOME/build-tools/36.0.0/zipalign" -P 16 -f 4 "$unsigned" "$apk"
(cd "$out" && sha256sum "$(basename "$apk")" | tee SHA256SUMS)
