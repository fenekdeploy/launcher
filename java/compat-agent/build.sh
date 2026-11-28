#!/bin/sh
# Builds compat-agent.jar from this folder (JDK 21: javac for Java 8, a jar with fixed
# dates and a manifest written here, so the same source gives the same bytes). CI
# checks the committed jar against a fresh build.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
javac --release 8 -encoding UTF-8 -Xlint:all,-options -Werror -d "$out/classes" $(find "$here/src" -name '*.java' | sort)
mkdir -p "$out/classes/META-INF"
printf 'Manifest-Version: 1.0\r\nPremain-Class: to.fenek.compat.Agent\r\nCan-Retransform-Classes: true\r\n\r\n' \
  > "$out/classes/META-INF/MANIFEST.MF"
jar --create --no-manifest --date=2026-01-01T00:00:00Z \
  --file "$here/compat-agent.jar" -C "$out/classes" META-INF/MANIFEST.MF -C "$out/classes" to
