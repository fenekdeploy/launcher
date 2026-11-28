#!/bin/sh
# Builds legacy-tweaker.jar from this folder (JDK 21: javac
# for Java 8, class files marked as Java 7's, a jar with fixed dates and no manifest,
# so the same source gives the same bytes). CI checks the committed jar against a
# fresh build.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
javac --release 8 -encoding UTF-8 -nowarn -d "$out/stubs" $(find "$here/stubs" -name '*.java' | sort)
javac --release 8 -encoding UTF-8 -Xlint:all,-options -Werror -cp "$out/stubs" -d "$out/classes" $(find "$here/src" -name '*.java' | sort)
# Class files of Java 7's format (51): FML before 1.6 reads every jar on the class
# path with ASM 4, which knows no newer one and prints an error for the whole jar at
# each start. The source uses nothing of Java 8's own (no lambdas, no
# interface methods with a body), so only the version number changes.
for class in $(find "$out/classes" -name '*.class' | sort); do
  [ "$(od -An -tx1 -j6 -N2 "$class" | tr -d ' \n')" = 0034 ] || { echo "unexpected class version: $class" >&2; exit 1; }
  printf '\063' | dd of="$class" bs=1 seek=7 count=1 conv=notrunc 2>/dev/null
done
jar --create --no-manifest --date=2026-01-01T00:00:00Z \
  --file "$here/legacy-tweaker.jar" -C "$out/classes" to
