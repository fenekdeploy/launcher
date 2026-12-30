#!/bin/sh
# Tests the Mac window part of compat-agent.jar: a stand-in of LWJGL 2's class does its
# window calls on the main thread and the rest on the game's, what they throw reaches the
# game, and a class that reads otherwise or a Java without Apple's queue is left as it is.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
for part in lwjgl apple changed; do
  mkdir "$t/$part"
  javac --release 8 -nowarn -d "$t/$part" $(find "$here/window/$part" -name '*.java')
done
run() { java "-javaagent:$agent=main-thread" -cp "$1" org.lwjgl.opengl.Window > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }

run "$t/lwjgl:$t/apple"
has '[launcher-compat] window calls on the main thread'
has 'view 1 2: main'
has 'current 2: game'
has 'update 2: main'
has 'update 6: main'
if grep -q 'update [345]' "$t/out"; then echo "an unchanged window updated"; cat "$t/out"; exit 1; fi
has 'clear 2: main'
has 'thrown: refused by the driver'
has 'window 1 resizable true: main'
has 'destroy 2: main'

run "$t/lwjgl"
has '[launcher-compat] window calls not on the main thread: no way there'
has 'view 1 2: game'
has 'destroy 2: game'

run "$t/changed:$t/apple"
has '[launcher-compat] window calls not on the main thread: no method'
has 'view 1 2: game'
has 'update 2: game'
echo "main thread: ok"
