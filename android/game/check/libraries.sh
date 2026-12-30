#!/usr/bin/env bash
# Tries the swap of mods' native libraries (android/game/host/libraries.c) on a computer's
# Java: the same method of the same runtime is taken over there as on a phone.
#   android/game/check/libraries.sh <Java home>...   (JDK 8, 17, 21 or 25 for Linux)
# Needs cc and a javac that builds for Java 8 (JDK 21 or older on the PATH).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS
include=$(dirname "$(dirname "$(readlink -f "$(command -v javac)")")")/include
flags=(-std=c11 -O2 -Wall -Wextra -Werror -Wshadow -Wconversion -Wno-sign-conversion
  -I"$include" -I"$include/linux" -I"$here/../host")

cc "${flags[@]}" -o "$work/check" "$here/libraries.c" "$here/../host/libraries.c" -ldl
# One library three ways: the mod's own, ours, and another build of the same size as the
# mod's, which must stay as it is.
for what in 1 2 3; do
  cc "${flags[@]}" -shared -fPIC -DWHAT=$what -DLIBRARY -o "$work/lib$what.so" "$here/libraries.c"
done
cc "${flags[@]}" -shared -fPIC -DJNA -o "$work/libjnidispatch.so" "$here/libraries.c" -ldl
[ "$(stat -c %s "$work/lib1.so")" = "$(stat -c %s "$work/lib3.so")" ]
javac -nowarn --release 8 -d "$work" -sourcepath "$here" "$here/LibrariesCheck.java" 2> /dev/null

list="$(stat -c %s "$work/lib1.so") $(sha256sum "$work/lib1.so" | cut -c1-64) $work/lib2.so"
for home in "$@"; do
  jvm=$(find "$home/" -name libjvm.so -path '*/server/*' | head -n 1)
  : "${jvm:?no Java in $home}"
  # Loaded under a name with a number, as mods unpack it.
  cp "$work/lib1.so" "$work/libmod-1.6.0-1$RANDOM.so"
  mod=$(ls "$work"/libmod-*.so)
  run() { LAUNCHER_LIBRARIES="$1" "$work/check" "$jvm" "$work" "$mod" "$work/lib3.so" \
    "$work/libjnidispatch.so" 2> /dev/null |
    tail -n 1; }
  expect() {
    [ "$1" = "$2" ] || { echo "libraries.sh: $home: $3: \"$1\", not \"$2\"" >&2; exit 1; }
  }
  # Junk around the line changes nothing; a line in no shape swaps nothing.
  expect "$(run "$(printf 'junk\n%s\n9 9 9' "$list")")" "watched 1: 2 3, by JNA 2 3" \
    "the mod's library is ours"
  # A mod told of our file itself (sqlite-jdbc's options) loads it, and the log says so.
  expect "$(LAUNCHER_LIBRARIES="$list" "$work/check" "$jvm" "$work" "$work/lib2.so" \
    "$work/lib3.so" "$work/libjnidispatch.so" 2>&1 > /dev/null |
    grep -c "own build of a mod's library: lib2.so")" \
    2 "ours named by the mod is told"
  expect "$(run "")" "watched 0: 1 3, by JNA 1 3" "nothing is swapped without a list"
  expect "$(run "${list/ / 0}")" "watched 0: 1 3, by JNA 1 3" "a broken line is left out"
  rm "$mod"
  echo "swapped on $("$home/bin/java" -version 2>&1 | head -n 1)"
done
