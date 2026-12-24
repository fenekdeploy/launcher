#!/bin/sh
# Tests the catch-up limit of compat-agent.jar on a stand-in of the game's frame: quick
# steps all go, no further one starts once a frame's took the asked time, a frame whose loop
# a mod ended takes none from the next one, a wrong option changes nothing, and without the agent, or at 0, the game's own 10 stays. The class of
# the frame comes from a loader that does not see the agent, as a mod loader's may not.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
javac --release 8 -nowarn -d "$t" "$here"/ticks/stand/*.java
run() { java "$1" -cp "$t" stand.Loop $2 > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }
hasnt() { if grep -qxF "$1" "$t/out"; then echo "unexpected: $1"; cat "$t/out"; exit 1; fi; }

run -ea ''
has 'steps 18'
has 'after a cut 6'
run "-javaagent:$agent=ticks=100" ''
has 'steps 18'
has 'lookalike 12'
has 'hook holds long'
hasnt 'hook holds java.lang.instrument.Instrumentation'
run "-javaagent:$agent=ticks=100" slow
has 'steps 5'
has 'after a cut 6'
run "-javaagent:$agent=ticks=100" 'slow replaced'
has 'steps 5'
run "-javaagent:$agent=ticks=0,say" slow
has 'steps 18'
run "-javaagent:$agent=ticks=501" slow
has '[launcher-compat] client steps not limited: limit'
has 'steps 18'
echo 'catch-up: all checks passed'
