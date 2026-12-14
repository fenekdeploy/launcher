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
# The hidden class maker needs Java 17's API; the old class becomes a Java 1.4 class file
# (major 48), which has no class constants.
javac --release 17 -nowarn -d "$t/a" "$here/labymod/hidden/Maker.java"
javac --release 17 -nowarn -d "$t/p" "$here/labymod/hidden/Payload.java" "$here/labymod/hidden/Finder.java" \
  "$here/labymod/hidden/Bean.java" "$here/labymod/hidden/Handler.java" "$here/labymod/hidden/Mbean.java" \
  "$here/labymod/hidden/HandlerNew.java"
# The twin: a method reference to System.load, and a call through a second copy of it.
javac --release 8 -nowarn -d "$t/a" "$here/labymod/twin/Twin.java"
javac --release 8 -nowarn -d "$t/tool" -sourcepath "$here/../src" "$here/labymod/tool/Twins.java"
java -cp "$t/tool" to.fenek.compat.Twins "$t/a/twin/Twin.class"
javac --release 8 -nowarn -d "$t/a" "$here/labymod/old/Old.java"
printf '\000\060' | dd of="$t/a/old/Old.class" bs=1 seek=6 count=2 conv=notrunc 2>/dev/null
javac --release 8 -nowarn -cp "$t/c:$t/a" -d "$t/a" "$here/labymod/addon/Addon.java" "$here/labymod/media/Player.java"
jar --create --file "$t/core.jar" -C "$t/c" .
jar --create --file "$t/root/addons/pinned.jar" -C "$t/a" .
cp "$t/root/addons/pinned.jar" "$t/root/addons/other.jar"
printf 'x' >> "$t/root/addons/other.jar"
# Any small file stands in for a native library: the guard refuses before it loads.
printf 'not a library' > "$t/root/lib.so"
printf 'not a library' > "$t/root/old.so"
mkdir -p "$t/root/vlc"
sum() { sha256sum "$1" | cut -d' ' -f1; }
list() {
  printf 'root\t%s\n' "$t/root"
  printf 'core\t%s\t%s\n' "$t/core.jar" "$(sum "$t/core.jar")"
  printf 'stub\tnet/labymod/core/main/AssetLoader\tapplyStagedUpdates\t()V\n'
  printf 'allow\t%s\n' "$(sum "$t/root/addons/pinned.jar")"
}
run() {
  java "-javaagent:$agent=labymod=$1" "-Dtest.native=$t/root/lib.so" "-Dtest.oldnative=$t/root/old.so" \
    "-Dtest.folder=$t/root/vlc" "-Dtest.hidden=$t/p/hidden/Payload.class" \
    "-Dtest.hiddenfinder=$t/p/hidden/Finder.class" "-Dtest.hiddenbean=$t/p/hidden/Bean.class" \
    "-Dtest.hiddenhandler=$t/p/hidden/Handler.class" "-Dtest.hiddenhandlernew=$t/p/hidden/HandlerNew.class" "-Dtest.hiddenmbean=$t/p/hidden/Mbean.class" ${jopt:-} \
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
has 'relative search path refused'
hasnt 'search path added'
has 'library opened'
has '[launcher-labymod] refused: native old.so'
has 'old native not loaded'
has '[launcher-labymod] refused: hidden class'
has 'hidden class refused'
hasnt 'hidden program started'
hasnt 'hidden reflection ran'
hasnt 'hidden bean ran'
hasnt 'hidden handler ran'
hasnt 'hidden handler made ran'
hasnt 'hidden mbean ran'
hasnt 'hidden class made'
has 'referenced native refused'
has 'twin native refused'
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
# A name in another case finds the same file where case does not count, so it counts here.
printf 'not a library' > "$t/root/vlc/libvlc.so"
jopt="-Djna.library.path=$t/root/vlc -Dtest.jna=VLC" run "$t/list" pinned.jar
has '[launcher-labymod] refused: native libvlc.so'
hasnt 'library opened'
# JNA's platform path and the working folder are searched too, when the game can write there.
jopt="-Djna.platform.library.path=$t/root/vlc" run "$t/list" pinned.jar
has '[launcher-labymod] refused: native libvlc.so'
hasnt 'library opened'
(cd "$t/root/vlc" && run "$t/list" pinned.jar)
has '[launcher-labymod] refused: native libvlc.so'
hasnt 'library opened'
rm "$t/root/vlc/libvlc.so"
# The user's frameworks folder of macOS, under the home the game started with.
mkdir -p "$t/home/Library/Frameworks"
printf 'not a library' > "$t/home/Library/Frameworks/libvlc.so"
jopt="-Duser.home=$t/home -Dtest.username=nobody" run "$t/list" pinned.jar
has '[launcher-labymod] refused: native libvlc.so'
hasnt 'library opened'
rm "$t/home/Library/Frameworks/libvlc.so"
# A system library of that name in a folder the game cannot write to is the system's
# (root writes everywhere, so this holds for other users only); one the game owns counts
# even read-only, since the game could have written the file before taking its right.
if [ "$(id -u)" != 0 ]; then
  mkdir -p "$t/system"
  printf 'not a library' > "$t/system/libvlc.so"
  chmod a-w "$t/system"
  jopt="-Djna.platform.library.path=$t/system" run "$t/list" pinned.jar
  has '[launcher-labymod] refused: native libvlc.so'
  hasnt 'library opened'
  # Changing user.name later does not make the game's own folder another user's.
  jopt="-Djna.platform.library.path=$t/system -Dtest.username=nobody" run "$t/list" pinned.jar
  has '[launcher-labymod] refused: native libvlc.so'
  hasnt 'library opened'
  chmod u+w "$t/system"
  # A folder of the system's, owned by another user, is the system's.
  for dir in /usr/lib/x86_64-linux-gnu /usr/lib/aarch64-linux-gnu /usr/lib; do
    if [ -f "$dir/libc.so.6" ]; then
      jopt="-Djna.platform.library.path=$dir -Dtest.jna=c" run "$t/list" pinned.jar
      has 'library opened'
      break
    fi
  done
fi

# A library by name: the JVM searches the path it started with, so changing the property
# later does not hide an unpinned file there.
mkdir -p "$t/libA" "$t/libB"
printf 'unpinned' > "$t/libA/libdemo.so"
printf 'pinned' > "$t/libB/libdemo.so"
{ list; printf 'native\t%s\n' "$(sum "$t/libB/libdemo.so")"; } > "$t/listlib"
jopt="-Djava.library.path=$t/libA -Dtest.libname=demo -Dtest.libpath=$t/libB" run "$t/listlib" pinned.jar
has '[launcher-labymod] refused: native libdemo.so'
has 'library by name not loaded'

# An addon remapped while the game runs: the same classes as its pinned jar load; a class
# the pinned jar lacks refuses the whole remapped jar.
jopt="-Dtest.remapfrom=$t/root/addons/pinned.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/list" remapped/v1/pinned.jar
has 'addon ran'
mkdir -p "$t/extra/addon"
cp "$t/a/addon/Addon.class" "$t/extra/addon/Extra.class"
cp "$t/root/addons/pinned.jar" "$t/grown.jar"
jar --update --file "$t/grown.jar" -C "$t/extra" addon/Extra.class
jopt="-Dtest.remapfrom=$t/grown.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/list" remapped/v1/pinned.jar
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'
# A library the pinned jar lacks, added while remapping, refuses it too.
mkdir -p "$t/extra2/natives"
printf 'not a library' > "$t/extra2/natives/added.so"
cp "$t/root/addons/pinned.jar" "$t/grown2.jar"
jar --update --file "$t/grown2.jar" -C "$t/extra2" natives/added.so
jopt="-Dtest.remapfrom=$t/grown2.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/list" remapped/v1/pinned.jar
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'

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
