#!/bin/sh
# Tests the spawn chunks default of compat-agent.jar: a stand-in of the game's rules
# class gets the asked radius, a wrong option changes nothing, and without the agent the
# game's own 2 stays. The same for stand-ins of the server class of games before the rule.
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
run "-javaagent:$agent=spawn=0,keep-rule"
has 'spawn 2'

server() {
  shape=$1
  shift
  rm -rf "$t/server"
  javac --release 8 -nowarn -d "$t/server" "$here/spawn/$shape/net/minecraft/server/MinecraftServer.java"
  java ${1:+"$1"} -cp "$t/server" net.minecraft.server.MinecraftServer ${2:+"$2"} > "$t/out" 2>&1
}

server ticket
has 'progress 11'
has 'spawn +11'
has 'ready'
server ticket "-javaagent:$agent=spawn=0,keep-rule"
has '[launcher-compat] spawn chunks: 0'
has '[launcher-compat] spawn chunks: 0 in the world'
has 'progress 1'
has 'moved -1'
has 'moved +1'
has 'spawn +1'
has 'ready'
server ticket "-javaagent:$agent=spawn=1"
has 'spawn +2'
has 'ready'
# A chunk that something else keeps ticking does not hold the world for ever.
server ticket "-javaagent:$agent=spawn=0" one-more
has 'ready'
# The same code in a class that is not the game's stays as it is.
mkdir -p "$t/other"
sed 's/net\.minecraft\.server/other.land/' "$here/spawn/ticket/net/minecraft/server/MinecraftServer.java" \
  > "$t/other/MinecraftServer.java"
javac --release 8 -nowarn -d "$t/other" "$t/other/MinecraftServer.java"
java "-javaagent:$agent=spawn=0" -cp "$t/other" other.land.MinecraftServer > "$t/out" 2>&1
has 'moved +11'
has 'spawn +11'
server loops
has 'made 625, 100 %'
# Never fewer than 2 around the spawn: the land a player comes in on must have its trees and
# lakes before the player.
for radius in 0 1; do
  server loops "-javaagent:$agent=spawn=$radius"
  has '[launcher-compat] spawn chunks: 2'
  has 'made 25, 100 %'
done
echo 'spawn chunks: all checks passed'
