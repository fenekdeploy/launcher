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
javac --release 8 -nowarn -d "$t/c" "$here/labymod/core/AssetLoader.java" "$here/labymod/jna/NativeLibrary.java" \
  "$here/labymod/jna/Native.java"
# The hidden class maker needs Java 17's API; the old class becomes a Java 1.4 class file
# (major 48), which has no class constants.
javac --release 17 -nowarn -d "$t/a" "$here/labymod/hidden/Maker.java"
javac --release 17 -nowarn -d "$t/p" "$here/labymod/hidden/Payload.java" "$here/labymod/hidden/Finder.java" \
  "$here/labymod/hidden/Bean.java" "$here/labymod/hidden/Handler.java" "$here/labymod/hidden/Mbean.java" \
  "$here/labymod/hidden/HandlerNew.java" "$here/labymod/hidden/Definer.java" \
  "$here/labymod/hidden/Fielder.java" "$here/labymod/hidden/Varer.java" \
  "$here/labymod/hidden/Heir.java" "$here/labymod/hidden/Updater.java"
javac --release 17 -nowarn -cp "$t/c" -d "$t/p" "$here/labymod/hidden/HeirJna.java"
# Java 21 has the calls by address as a preview, so their class runs only with it on.
javac --release 21 --enable-preview -nowarn -d "$t/f" "$here/labymod/foreign/Foreign.java" 2>/dev/null
# The twin: a method reference to System.load, and a call through a second copy of it.
javac --release 8 -nowarn -d "$t/a" "$here/labymod/twin/Twin.java"
javac --release 8 -nowarn -d "$t/tool" -sourcepath "$here/../src" "$here/labymod/tool/Twins.java"
java -cp "$t/tool" to.fenek.compat.Twins "$t/a/twin/Twin.class"
javac --release 8 -nowarn -d "$t/a" "$here/labymod/old/Old.java"
javac --release 8 -nowarn -cp "$agent" -d "$t/a" "$here/labymod/made/Maker.java" \
  "$here/labymod/made/Caller.java" "$here/labymod/made/Namer.java"
javac --release 8 -nowarn -d "$t/m" "$here/labymod/made/Starter.java"
printf '\000\060' | dd of="$t/a/old/Old.class" bs=1 seek=6 count=2 conv=notrunc 2>/dev/null
javac --release 8 -nowarn -cp "$t/c:$t/a" -d "$t/a" "$here/labymod/addon/Addon.java" "$here/labymod/media/Player.java" \
  "$here/labymod/media/Heir.java"
# A class of the addon that uses the game, built against its obfuscated names; the copy
# LabyMod would write names the game's class and members as the running game does.
javac --release 8 -nowarn -d "$t/go" "$here/labymod/remap/a.java"
javac --release 8 -nowarn -d "$t/gn" "$here/labymod/remap/Game.java"
mkdir -p "$t/uo" "$t/un" "$t/us" "$t/uw"
sed 's/GAME/net.minecraft.a/g; s/FIELD/b/g; s/STATIC/c/g; s/METHOD/d/g' \
  "$here/labymod/remap/Uses.java" > "$t/uo/Uses.java"
sed 's/GAME/net.minecraft.client.Game/g; s/FIELD/label/g; s/STATIC/echo/g; s/METHOD/name/g' \
  "$here/labymod/remap/Uses.java" > "$t/un/Uses.java"
# The wrapper that starts LabyMod is under Minecraft's name, but no class of the game.
mkdir -p "$t/ug" "$t/ul"
sed 's/net.minecraft.client/net.minecraft.launchwrapper/' "$here/labymod/remap/Game.java" > "$t/ug/Game.java"
sed 's/net.minecraft.client/net.minecraft.launchwrapper/g' "$t/un/Uses.java" > "$t/ul/Uses.java"
javac --release 8 -nowarn -d "$t/gn" "$t/ug/Game.java"
sed 's/"kept"/"changed"/' "$t/un/Uses.java" > "$t/us/Uses.java"
sed 's/"the start"/"the end"/' "$t/un/Uses.java" > "$t/uw/Uses.java"
javac --release 8 -nowarn -d "$t/a" "$here/labymod/remap/Where.java"
javac --release 8 -nowarn -cp "$t/go:$t/a" -d "$t/a" "$t/uo/Uses.java"
javac --release 8 -nowarn -cp "$t/gn:$t/a" -d "$t/un" "$t/un/Uses.java"
javac --release 8 -nowarn -cp "$t/gn:$t/a" -d "$t/us" "$t/us/Uses.java"
javac --release 8 -nowarn -cp "$t/gn:$t/a" -d "$t/uw" "$t/uw/Uses.java"
javac --release 8 -nowarn -cp "$t/gn:$t/a" -d "$t/ul" "$t/ul/Uses.java"
# The same addon class with other code, as a remapped jar could carry it.
mkdir -p "$t/tam"
sed 's/"addon ran"/"tampered addon ran"/' "$here/labymod/addon/Addon.java" > "$t/tam/Addon.java"
javac --release 8 -nowarn -cp "$t/c:$t/a" -d "$t/tam" "$t/tam/Addon.java"
jar --create --file "$t/core.jar" -C "$t/c" .
# What an addon holds beside its classes: its mixins' settings and an access widener.
printf '{"mixins":["Real"]}' > "$t/a/addon.mixins.json"
printf 'accessWidener v1 vanilla\naccessible field net/minecraft/a b Ljava/lang/String;\n' \
  > "$t/a/addon.accesswidener"
printf 'Manifest-Version: 1.0\nMade-By: addon\n\nName: addon/Addon.class\nSHA-256-Digest: eA==\n' > "$t/mf"
jar --create --file "$t/root/addons/pinned.jar" --manifest "$t/mf" -C "$t/a" .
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
    "-Dtest.folder=$t/root/vlc" "-Dtest.made=$t/m/made/Starter.class" "-Dtest.hidden=$t/p/hidden/Payload.class" \
    "-Dtest.hiddenfinder=$t/p/hidden/Finder.class" "-Dtest.hiddenbean=$t/p/hidden/Bean.class" \
    "-Dtest.hiddenhandler=$t/p/hidden/Handler.class" "-Dtest.hiddenhandlernew=$t/p/hidden/HandlerNew.class" "-Dtest.hiddenmbean=$t/p/hidden/Mbean.class" \
    "-Dtest.hiddendefiner=$t/p/hidden/Definer.class" "-Dtest.hiddenfielder=$t/p/hidden/Fielder.class" \
    "-Dtest.hiddenvarer=$t/p/hidden/Varer.class" "-Dtest.hiddenheir=$t/p/hidden/Heir.class" \
    "-Dtest.hiddenheirjna=$t/p/hidden/HeirJna.class" "-Dtest.hiddenupdater=$t/p/hidden/Updater.class" ${jopt:-} \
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
has 'native error UnsatisfiedLinkError'
has 'java library loaded'
has 'unknown library UnsatisfiedLinkError'
has '[launcher-labymod] refused: program'
has 'program not started'
has '[launcher-labymod] refused: native vlc'
has 'search path refused'
has 'relative search path refused'
hasnt 'search path added'
has 'library opened'
has 'unpacked UnsatisfiedLinkError'
hasnt 'unpacked library opened'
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
hasnt 'hidden definer ran'
hasnt 'hidden field ran'
hasnt 'hidden variable handle ran'
hasnt 'hidden heir ran'
hasnt 'hidden library heir ran'
hasnt 'hidden updater ran'
has 'library heir refused'
hasnt 'library heir ran'
has 'referenced native refused'
has 'twin native refused'
has 'made program not started'
hasnt 'made program started'
has '[launcher-labymod] refused: agent'
has 'agent refused: SecurityException'
hasnt 'agent took an option'
has "agent's namer refused: ClassFormatError"
hasnt 'agent named'
has 0

# A jar other code of the game holds locked could change once that code lets it go, where
# only the lock keeps it (Windows): it defines nothing. The guard's own lock is no such.
jopt="-Dos.name=Windows" run "$t/list" pinned.jar
has 'addon ran'
jopt="-Dos.name=Windows -Dtest.locked=$t/root/addons/pinned.jar" run "$t/list" pinned.jar
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'

# Native functions by address are LWJGL's own jar's alone: neither another pinned jar's in
# its folder, nor one's in its place that holds more than LWJGL.
lwjgl="$t/root/libraries/org/lwjgl/lwjgl"
mkdir -p "$lwjgl/1" "$lwjgl/2"
jar --create --file "$lwjgl/1/lwjgl-1.jar" -C "$t/f" .
jar --create --file "$lwjgl/1/other.jar" --manifest "$t/mf" -C "$t/f" .
jar --create --file "$lwjgl/2/lwjgl-2.jar" -C "$t/f" . -C "$t/m" .
{ list; for each in "$lwjgl"/*/*.jar; do printf 'allow\t%s\n' "$(sum "$each")"; done; } > "$t/listforeign"
for each in 1/other.jar 2/lwjgl-2.jar; do
  jopt="--enable-preview -Dtest.foreign=$lwjgl/$each" run "$t/listforeign" pinned.jar
  has '[launcher-labymod] refused: native by address, org.lwjgl.system.ffm.Foreign'
  has 'linker refused'
  has 'lookup refused'
done
jopt="--enable-preview -Dtest.foreign=$lwjgl/1/lwjgl-1.jar" run "$t/listforeign" pinned.jar
hasnt '[launcher-labymod] refused: native by address, org.lwjgl.system.ffm.Foreign'
has 'linker made'
has 'lookup tried'

# LWJGL's own jar outside that folder counts only while held by the guard's own lock (see pinned.jar above).
own="$t/lib/org/lwjgl/lwjgl/1/lwjgl-1.jar"
mkdir -p "$(dirname "$own")"
cp "$lwjgl/1/lwjgl-1.jar" "$own"
{ list; printf 'laby\t%s\n' "$own"; } > "$t/listown"
jopt="-Dos.name=Windows --enable-preview -Dtest.foreign=$own" run "$t/listown" pinned.jar
has 'linker made'
jopt="-Dos.name=Windows --enable-preview -Dtest.foreign=$own -Dtest.locked=$own" run "$t/listown" pinned.jar
has '[launcher-labymod] refused: native by address, org.lwjgl.system.ffm.Foreign'
has 'linker refused'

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
# A remapped jar whose classes name the game otherwise, and nothing else, loads.
cp "$t/root/addons/pinned.jar" "$t/renamed.jar"
jar --update --file "$t/renamed.jar" -C "$t/un" addon/Uses.class
jopt="-Dtest.remapfrom=$t/renamed.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/list" remapped/v1/pinned.jar
hasnt '[launcher-labymod] refused: pinned.jar'
has 'addon ran'
# A renamed class whose string changed too refuses the jar.
cp "$t/root/addons/pinned.jar" "$t/restrung.jar"
jar --update --file "$t/restrung.jar" -C "$t/us" addon/Uses.class
jopt="-Dtest.remapfrom=$t/restrung.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/list" remapped/v1/pinned.jar
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'
# So does a class of the same name with other code: the names alone prove nothing.
cp "$t/root/addons/pinned.jar" "$t/tampered.jar"
jar --update --file "$t/tampered.jar" -C "$t/tam" addon/Addon.class
jopt="-Dtest.remapfrom=$t/tampered.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/list" remapped/v1/pinned.jar
has '[launcher-labymod] refused: pinned.jar'
hasnt 'tampered addon ran'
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

# Everything else in it must be the addon's own bytes: a mixin's annotation, the mixins'
# settings, a service and the manifest's attributes each steer code that is loaded.
remapped() {
  jopt="-Dtest.remapfrom=$1 -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
    run "$t/list" remapped/v1/pinned.jar
}
changed() { # a file's path in the jar, its folder
  cp "$t/root/addons/pinned.jar" "$t/changed.jar"
  jar --update --file "$t/changed.jar" -C "$2" "$1"
  remapped "$t/changed.jar"
}
refused() {
  changed "$1" "$2"
  has '[launcher-labymod] refused: pinned.jar'
  hasnt 'addon ran'
}
refused addon/Uses.class "$t/uw"
refused addon/Uses.class "$t/ul"
mkdir -p "$t/ch/META-INF/services" "$t/ok"
printf '{"mixins":["Other"]}' > "$t/ch/addon.mixins.json"
refused addon.mixins.json "$t/ch"
printf 'addon.Addon\n' > "$t/ch/META-INF/services/java.lang.Runnable"
refused META-INF/services/java.lang.Runnable "$t/ch"
# An access widener may name the game's classes otherwise, never one of the JDK or LabyMod.
printf 'accessWidener v1 named\naccessible class java/lang/Runtime\n' > "$t/ch/addon.accesswidener"
refused addon.accesswidener "$t/ch"
widened() { # the widener's lines, in a jar whose classes are remapped too
  printf "accessWidener v1 named\n$1" > "$t/ok/addon.accesswidener"
  cp "$t/renamed.jar" "$t/changed.jar"
  jar --update --file "$t/changed.jar" -C "$t/ok" addon.accesswidener
  remapped "$t/changed.jar"
}
line='accessible field net/minecraft/client/Game label Ljava/lang/String;\n'
widened "$line"
has 'addon ran'
# The remapper drops a line it cannot change; it adds none and changes no access.
widened ''
has 'addon ran'
for wrong in "$line$line" "${line}accessible class net/minecraft/client/Other\n" \
  'mutable field net/minecraft/client/Game label Ljava/lang/String;\n' \
  'accessible method net/minecraft/client/Game label Ljava/lang/String;\n' \
  'accessible field net/minecraft/client/Other label Ljava/lang/String;\n' \
  'accessible field net/minecraft/client/Game label I\n'; do
  widened "$wrong"
  has '[launcher-labymod] refused: pinned.jar'
  hasnt 'addon ran'
done
# The remapper drops the manifest's signatures; its main attributes stay the addon's.
remanifest() {
  printf "$1" > "$t/mf2"
  jar --create --file "$t/changed.jar" --manifest "$t/mf2" -C "$t/a" .
  remapped "$t/changed.jar"
}
remanifest 'Manifest-Version: 1.0\nMade-By: addon\n'
has 'addon ran'
remanifest 'Manifest-Version: 1.0\nMade-By: addon\n\nName: addon/Addon.class\nSHA-256-Digest: eA==\n'
has 'addon ran'
remanifest 'Manifest-Version: 1.0\nMade-By: addon\n\nName: addon/Addon.class\nSealed: true\n'
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'
remanifest 'Manifest-Version: 1.0\nMade-By: addon\nClass-Path: other.jar\n'
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'
jar --create --file "$t/changed.jar" --no-manifest -C "$t/a" .
remapped "$t/changed.jar"
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'
# A section that says more than its entry's sum stays.
printf 'Manifest-Version: 1.0\nMade-By: addon\n\nName: addon/\nSealed: true\n' > "$t/mf3"
mkdir -p "$t/keep"
mv "$t/root/addons/pinned.jar" "$t/keep/pinned.jar"
jar --create --file "$t/root/addons/pinned.jar" --manifest "$t/mf3" -C "$t/a" .
{ list; } > "$t/listsealed"
jar --create --file "$t/changed.jar" --manifest "$t/mf3" -C "$t/a" .
jopt="-Dtest.remapfrom=$t/changed.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/listsealed" remapped/v1/pinned.jar
has 'addon ran'
printf 'Manifest-Version: 1.0\nMade-By: addon\n' > "$t/mf4"
jar --create --file "$t/changed.jar" --manifest "$t/mf4" -C "$t/a" .
jopt="-Dtest.remapfrom=$t/changed.jar -Dtest.remapto=$t/root/addons/remapped/v1/pinned.jar" \
  run "$t/listsealed" remapped/v1/pinned.jar
has '[launcher-labymod] refused: pinned.jar'
hasnt 'addon ran'
mv "$t/keep/pinned.jar" "$t/root/addons/pinned.jar"

run "$t/list" other.jar
has '[launcher-labymod] refused: other.jar'
hasnt 'addon ran'
has 'addon not loaded: ClassFormatError'

{ list; printf 'native\t%s\n' "$(sum "$t/root/lib.so")"; } > "$t/list2"
run "$t/list2" pinned.jar
hasnt '[launcher-labymod] refused: native lib.so'
has 'unpacked library opened'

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
mkdir -p "$t/root/natives/discord" "$t/root/cache/transform-cache"
printf 'sdk' > "$t/root/natives/discord/discord_game_sdk.so"
printf 'class' > "$t/root/cache/transform-cache/cached.bin"
run "$t/list" pinned.jar
has 'addon ran'
test ! -e "$t/root/cache/transform-cache" || { echo "LabyMod's class cache was kept"; exit 1; }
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
