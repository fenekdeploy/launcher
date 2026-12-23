#!/bin/sh
# Tests the spawn chunks default of compat-agent.jar: a stand-in of the game's rules
# class gets the asked radius, a wrong option changes nothing, and without the agent the
# game's own 2 stays.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
javac --release 8 -nowarn -d "$t" "$here"/spawn/stand/*.java
run() { java "$@" -cp "$t" stand.Rules > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }

run
has 'spawn 2'
run "-javaagent:$agent=spawn=0"
has '[launcher-compat] spawn chunks: 0'
has 'spawn 0'
run "-javaagent:$agent=spawn=1"
has 'spawn 1'
run "-javaagent:$agent=spawn=9"
has '[launcher-compat] spawn chunks not changed: radius'
has 'spawn 2'
echo 'spawn chunks: all checks passed'
