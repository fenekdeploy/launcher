#!/bin/sh
# Tests the part of compat-agent.jar for OptiFine on a new Forge 1.20.1: a stand-in of the
# game's class of names gets back the methods OptiFine's copy lacks. Without OptiFine, or
# under other names of its members, the class is left as it is.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
for kind in old other; do
  # As the game's own classes: Java 17's class files, checked by the stricter verifier.
  javac --release 17 -nowarn -d "$t/$kind" "$here/forge-names/$kind/ResourceLocation.java" \
    "$here"/forge-names/loader/*.java "$here/forge-names/Game.java"
done
printf '{"servers":[]}' > "$t/servers.json"
run() { java -Xverify:all "$@" > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }
none() { if grep -q "$1" "$t/out"; then echo "unexpected: $1"; cat "$t/out"; exit 1; fi; }

# What every launcher passes in every game, older ones too.
with="-javaagent:$agent=servers=$t/servers.json"
run -cp "$t/old" Game optifine
has 'parse missing'
run "$with" -cp "$t/old" Game optifine
has '[launcher-compat] forge names: given back'
has 'parse a:b'
has 'fromNamespaceAndPath a:b'
has 'withDefaultNamespace minecraft:b'
has 'bySeparator a:b'
run "$with" -cp "$t/old" Game
none 'forge names'
has 'parse missing'
run "$with" -cp "$t/other" Game optifine
none 'forge names'
has 'parse missing'
echo 'forge names: all checks passed'
