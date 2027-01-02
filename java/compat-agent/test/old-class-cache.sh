#!/bin/sh
# Tests that compat-agent.jar turns off the class cache of launchers up to 1.3.0: at a
# game's start its archive goes, no dump waits and its tries are used up, for that Java's
# folder alone, and never in the folder newer launchers keep theirs in. A game on Java 21
# keeps its cache.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
fail() { echo "$1"; exit 1; }

java -XshowSettings:properties -version 2>&1 | grep -q 'java.specification.version = 21' \
  || fail 'this test needs Java 21, whose games keep their cache'

# The Java stands where the app keeps its own.
home=runtimes/app/android-aarch64/21/jre/ab
mkdir -p "$t/$(dirname "$home")" "$t/cache"
jlink --add-modules java.instrument --output "$t/$home"
mkdir "$t/classes"
printf 'public class Game { public static void main(String[] a) { System.out.println("played"); } }' > "$t/Game.java"
bin=$(dirname "$(command -v javac)")
"$bin/javac" -d "$t/classes" "$t/Game.java"
# The runners have no Java 17 to play on: this calls what the agent does on it.
mkdir "$t/turn"
cat > "$t/Turn.java" <<'E'
package to.fenek.compat;

public class Turn {
    public static void main(String[] a) throws Exception {
        OldClassCache.turnOff(new java.io.File(a[0]), a[1]);
    }
}
E
"$bin/javac" -cp "$agent" -d "$t/turn" "$t/Turn.java"

ours=0123456789abcdef0123456789abcdef
other=1123456789abcdef0123456789abcdef
fill() {
  mkdir -p "$1"
  # As Android's JSONObject writes it.
  printf '{"javaHome":"%s","classpath":[]}' "$(printf '%s' "$2" | sed 's|/|\\/|g')" > "$1/dump.json"
  touch "$1/app.jsa" "$1/app.jsa.part"
}
fill "$t/no_backup/cds/$ours" "/data/data/app/$home"
fill "$t/no_backup/cds/$other" "/data/data/app/runtimes/app/android-aarch64/25/jre/ab"
fill "$t/no_backup/class-cache/$ours" "/data/data/app/$home"
echo "$ours" > "$t/no_backup/cds/pending"

"$t/$home/bin/java" -Djava.io.tmpdir="$t/cache" "-javaagent:$agent=ticks=100" -cp "$t/classes" Game | grep -qx played \
  || fail 'the game did not run'
cd "$t/no_backup"
[ -e "cds/$ours/app.jsa" ] && [ -e cds/pending ] && [ ! -e "cds/$ours/tries" ] \
  || fail 'a game on Java 21 lost its cache'

java -cp "$agent:$t/turn" to.fenek.compat.Turn "$t/no_backup/cds" "/data/user/0/app/$home"
[ ! -e "cds/$ours/app.jsa" ] && [ ! -e "cds/$ours/app.jsa.part" ] || fail 'the archive stayed'
[ "$(cat "cds/$ours/tries")" = 3 ] || fail 'the dumps are not used up'
[ ! -e cds/pending ] || fail 'a dump still waits'
[ -e "cds/$other/app.jsa" ] && [ ! -e "cds/$other/tries" ] || fail "another Java's archive was touched"
[ -e "class-cache/$ours/app.jsa" ] && [ ! -e "class-cache/$ours/tries" ] || fail "a newer launcher's archive was touched"
echo 'old class cache: all checks passed'
