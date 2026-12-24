#!/bin/sh
# Tests the Flywheel part of compat-agent.jar: a stand-in of its class gets room for the
# number it writes past its memory, one whose size is right already is left as it is, and
# without the agent the short size stays.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
javac --release 8 -nowarn -d "$t/short" "$here"/flywheel/uniform/*.java
javac --release 8 -nowarn -d "$t/fixed" "$here"/flywheel/uniform/UniformBuffer.java \
  "$here"/flywheel/fixed/LevelUniforms.java
main=dev.engine_room.flywheel.backend.engine.uniform.LevelUniforms
run() { cp="$1"; shift; java "$@" -cp "$t/$cp" "$main" > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }

run short
has 'size 112'
run short "-javaagent:$agent=flywheel"
has '[launcher-compat] flywheel: room for the world'"'"'s numbers'
has 'size 116'
run fixed "-javaagent:$agent=flywheel"
has '[launcher-compat] flywheel not changed: another size'
has 'size 116'
echo 'flywheel: all checks passed'
