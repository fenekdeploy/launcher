#!/bin/sh
# Tests the part of compat-agent.jar for Phosphor beside a newer Mixin: read through a
# stand-in of the old game's class loader, its class loses the slice of its variable
# change and keeps the rest; another mod's class keeps its own.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
# Java 8's class files, which 1.12.2 and its mods are.
javac --release 8 -nowarn -Xlint:-options -d "$t/game" $(find "$here/phosphor" -name '*.java')
printf '{"servers":[]}' > "$t/servers.json"
run() { java -Xverify:all "$@" > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }
none() { if grep -q "$1" "$t/out"; then echo "unexpected: $1"; cat "$t/out"; exit 1; fi; }

with="-javaagent:$agent=servers=$t/servers.json"
phosphor=me.jellysquid.mods.phosphor.mixins.lighting.common
run -cp "$t/game" Game "$phosphor"
has 'slice FIELD'
run "$with" -cp "$t/game" Game "$phosphor"
has '[launcher-compat] phosphor: fits the newer mixin'
has 'no class null'
has 'slice NONE'
has 'rest setBlockState STORE 1 13 flag 1 true'
has 'redirect FIELD'
run "$with" -cp "$t/game" Game other
none 'phosphor'
has 'slice FIELD'
echo 'phosphor: all checks passed'
