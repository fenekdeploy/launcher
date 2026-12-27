#!/bin/sh
# Tests the low file numbers part of compat-agent.jar (Linux): with 300 files open, what a
# stand-in of GLFW's glfwInit opens gets a low number with the agent and a high one
# without it, its answer passes through, and a class without glfwInit is left as it is.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
javac --release 8 -nowarn -d "$t/glfw" "$here"/low-files/org/lwjgl/glfw/GLFW.java
javac --release 8 -nowarn -d "$t/other" "$here"/low-files/other/org/lwjgl/glfw/GLFW.java
run() { cp="$1"; shift; java "$@" -cp "$t/$cp" org.lwjgl.glfw.GLFW > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }

run glfw
has 'number high'
run glfw "-javaagent:$agent=low-files"
has '[launcher-compat] low files: kept for the window'
has 'number low'
has 'init true, again true, mods 300'
run other "-javaagent:$agent=low-files"
has '[launcher-compat] low files not kept: another GLFW'
has 'other'
echo 'low files: all checks passed'
