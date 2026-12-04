#!/bin/sh
# Tests the LabyMod guard of compat-agent.jar against stand-ins: a "core" whose
# patch point must be emptied, a pinned addon (runs, its native loads only when pinned,
# its program never starts, JNA gets no folder to search and no unpinned file of a plain
# name), an unpinned addon (refused), and a missing patch point (the game stops). The patch points of a real LabyMod build are checked by
# scripts/labymod-pin.mjs against its core.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
mkdir -p "$t/c" "$t/a" "$t/root/addons" "$t/root/assets"
# JNA's stand-in sits in the core jar, where the game finds it.
javac --release 8 -nowarn -d "$t/c" "$here/labymod/core/AssetLoader.java" "$here/labymod/jna/NativeLibrary.java"
javac --release 8 -nowarn -cp "$t/c" -d "$t/a" "$here/labymod/addon/Addon.java" "$here/labymod/media/Player.java"
jar --create --file "$t/core.jar" -C "$t/c" .
jar --create --file "$t/root/addons/pinned.jar" -C "$t/a" .
cp "$t/root/addons/pinned.jar" "$t/root/addons/other.jar"
printf 'x' >> "$t/root/addons/other.jar"
# Any small file stands in for a native library: the guard refuses before it loads.
printf 'not a library' > "$t/root/lib.so"
mkdir -p "$t/root/vlc"
sum() { sha256sum "$1" | cut -d' ' -f1; }
list() {
  printf 'root\t%s\n' "$t/root"
  printf 'core\t%s\t%s\n' "$t/core.jar" "$(sum "$t/core.jar")"
  printf 'stub\tnet/labymod/core/main/AssetLoader\tapplyStagedUpdates\t()V\n'
  printf 'allow\t%s\n' "$(sum "$t/root/addons/pinned.jar")"
}
run() {
  java "-javaagent:$agent=labymod=$1" "-Dtest.native=$t/root/lib.so" "-Dtest.folder=$t/root/vlc" ${jopt:-} \
    -cp "$t/core.jar" net.labymod.core.main.AssetLoader "$t/root/addons/$2" > "$t/out" 2>&1 \
    && echo 0 >> "$t/out" || echo "$?" >> "$t/out"
}
has() { grep -qxF "$1" "$t/out" || { echo "missing: $1"; cat "$t/out"; exit 1; }; }
hasnt() { if grep -qxF "$1" "$t/out"; then echo "unexpected: $1"; cat "$t/out"; exit 1; fi; }

list > "$t/list"
run "$t/list" pinned.jar
has '[launcher-labymod] guard on'
hasnt 'staged updates applied'
has 'core ran'
has 'addon ran'
has '[launcher-labymod] refused: native lib.so'
has 'native not loaded'
has '[launcher-labymod] refused: program'
has 'program not started'
has '[launcher-labymod] refused: native vlc'
has 'search path refused'
hasnt 'search path added'
has 'library opened'
has 0

# A plain name JNA would find as an unpinned file in jna.library.path is refused.
printf 'not a library' > "$t/root/vlc/libvlc.so"
jopt="-Djna.library.path=$t/root/vlc" run "$t/list" pinned.jar
has '[launcher-labymod] refused: native libvlc.so'
has 'library refused'
hasnt 'library opened'
rm "$t/root/vlc/libvlc.so"
# So is a versioned file of that name, which JNA takes when the plain one is missing.
printf 'not a library' > "$t/root/vlc/libvlc.so.5"
jopt="-Djna.library.path=$t/root/vlc" run "$t/list" pinned.jar
has '[launcher-labymod] refused: native libvlc.so.5'
has 'library refused'
hasnt 'library opened'
rm "$t/root/vlc/libvlc.so.5"

run "$t/list" other.jar
has '[launcher-labymod] refused: other.jar'
hasnt 'addon ran'
has 'addon not loaded: ClassFormatError'

{ list; printf 'native\t%s\n' "$(sum "$t/root/lib.so")"; } > "$t/list2"
run "$t/list2" pinned.jar
hasnt '[launcher-labymod] refused: native lib.so'

{ list; printf 'stub\tnet/labymod/core/main/AssetLoader\tgone\t()V\n'; } > "$t/list3"
run "$t/list3" pinned.jar
has '[launcher-labymod] stopped: patch point AssetLoader'
hasnt 'core ran'
has 75

# A jar outside LabyMod's folder that the launcher did not verify defines nothing.
mkdir -p "$t/elsewhere"
cp "$t/root/addons/pinned.jar" "$t/elsewhere/pinned.jar"
java "-javaagent:$agent=labymod=$t/list" "-Dtest.native=$t/root/lib.so" \
  -cp "$t/core.jar" net.labymod.core.main.AssetLoader "$t/elsewhere/pinned.jar" > "$t/out" 2>&1 || true
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'

# Clearing the remapped folders never follows a link out of LabyMod's folder (a Windows
# junction is the same case there; this runs where links can be made).
mkdir -p "$t/outside" "$t/root/addons/bundled"
echo keep > "$t/outside/keep.txt"
ln -s "$t/outside" "$t/root/addons/remapped"
ln -s "$t/outside" "$t/root/addons/bundled/remapped"
mkdir -p "$t/root/natives/discord"
printf 'sdk' > "$t/root/natives/discord/discord_game_sdk.so"
run "$t/list" pinned.jar
has 'addon ran'
test -f "$t/outside/keep.txt" || { echo "a link was followed"; exit 1; }
test ! -e "$t/root/addons/remapped" || { echo "the link was kept"; exit 1; }
test ! -e "$t/root/natives/discord/discord_game_sdk.so" || { echo "an unpinned SDK was kept"; exit 1; }

# A patch point in a pinned library beside the core (the account manager's) is found
# there and emptied; one in no jar stops the game.
mkdir -p "$t/l"
javac --release 8 -nowarn -d "$t/l" "$here/labymod/library/AccountManager.java"
jar --create --file "$t/library.jar" -C "$t/l" .
{ list; printf 'code\t%s\n' "$t/library.jar"
  printf 'stub\tnet/labymod/accountmanager/AccountManager\tregisterMinecraftStorages\t()V\n'; } > "$t/list5"
java "-javaagent:$agent=labymod=$t/list5" "-Dtest.native=$t/root/lib.so" \
  -cp "$t/core.jar:$t/library.jar" net.labymod.core.main.AssetLoader > "$t/out" 2>&1 \
  && echo 0 >> "$t/out" || echo "$?" >> "$t/out"
has 'core ran'
hasnt 'launcher storages read'
has 0
{ list; printf 'stub\tnet/labymod/accountmanager/AccountManager\tregisterMinecraftStorages\t()V\n'; } > "$t/list6"
run "$t/list6" pinned.jar
has '[launcher-labymod] stopped: patch point AccountManager'
hasnt 'core ran'
has 75

printf 'core\t%s\t%s\n' "$t/core.jar" "0000000000000000000000000000000000000000000000000000000000000000" > "$t/list4"
run "$t/list4" pinned.jar
has '[launcher-labymod] stopped: no list'
has 75
echo "labymod guard: ok"
