#!/bin/sh
# Tests the Flywheel part of compat-agent.jar: a stand-in of its class gets room for the
# number it writes past its memory, one whose size is right already is left as it is, and
# without the agent the short size stays. An older Flywheel's class answers that it can draw
# no shaders with gl4es, and is left as it is with another OpenGL or when it asks otherwise.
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

main=com.jozufozu.flywheel.backend.Backend
for kind in shaders shaders-static shaders-other; do
  javac --release 8 -nowarn -d "$t/$kind" "$here/flywheel/$kind/Backend.java"
done
for kind in shaders shaders-static; do
  LAUNCHER_GL=gl4es run "$kind"
  has 'gl20 true, buffers true, instancing true'
  LAUNCHER_GL=gl4es run "$kind" "-javaagent:$agent=flywheel"
  has '[launcher-compat] flywheel: drawn without shaders'
  has 'gl20 false, buffers false, instancing false'
  LAUNCHER_GL=zink run "$kind" "-javaagent:$agent=flywheel"
  has 'gl20 true, buffers true, instancing true'
done
LAUNCHER_GL=gl4es run shaders-other "-javaagent:$agent=flywheel"
has '[launcher-compat] flywheel still with shaders: another version'
has 'gl20 true'
echo 'flywheel: all checks passed'
