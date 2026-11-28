#!/bin/sh
# Tests the Low integrity write check of compat-agent.jar: a stand-in of the
# JDK's Windows provider whose access check says no answers yes once changed, a missing
# file still throws, a method that is not there changes nothing, and the real agent does
# nothing without the sandbox's variable.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS LAUNCHER_LOW_GAME || true
mkdir -p "$t/s" "$t/a"
javac --release 8 -nowarn -d "$t/s" "$here"/low/stand/*.java
javac --release 8 -nowarn -cp "$agent" -d "$t/a" "$here/low/agent/LowWritesProbe.java"
( cd "$t/a" && unzip -q "$agent" 'to/*' )
printf 'Manifest-Version: 1.0\r\nPremain-Class: to.fenek.compat.LowWritesProbe\r\nCan-Retransform-Classes: true\r\n\r\n' > "$t/manifest"
jar --create --file "$t/probe.jar" --manifest "$t/manifest" -C "$t/a" .
run() { java "$@" -cp "$t/s" stand.Provider > "$t/out" 2>&1; }
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }
hasnt() { if grep -qF "$1" "$t/out"; then echo "unexpected: $1"; cat "$t/out"; exit 1; fi; }

run
has 'there: false'
has 'missing: no such file'

run "-javaagent:$t/probe.jar"
has 'changed'
has 'there: true'
has 'missing: no such file'

run "-javaagent:$t/probe.jar=wrong"
has 'not changed: no method'
has 'there: false'

# The real agent: nothing without the variable, and no Windows provider elsewhere.
run "-javaagent:$agent=low"
hasnt '[launcher-compat]'
has 'there: false'
LAUNCHER_LOW_GAME=1 run "-javaagent:$agent=low"
if [ "$(uname -s)" = Linux ] || [ "$(uname -s)" = Darwin ]; then
  has '[launcher-compat] low writes not on: no provider'
fi
echo "low writes: ok"
