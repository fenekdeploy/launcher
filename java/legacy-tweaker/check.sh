#!/bin/sh
# Starts stand-in games through Mojang's launchwrapper (Java 8 at $JAVA8):
# - before 1.6 (launchwrapper 1.5, its default tweaker): the game thread must see
#   the game folder; without the tweaker it sees none, since launchwrapper sets it
#   only at the end of main; and its sound addresses must lead to the files on disk
#
# - the oldest games (AlphaVanillaTweaker, launchwrapper 1.5 and 1.6): a window its
#   player closes ends the game with code 1, and only the launcher's tweaker says so
#   first; when a shutdown hook hangs, as Classic's do on Windows, only the launcher's
#   tweaker still ends the game. These open a window, so without a display the script
#   runs under xvfb-run;
# - ModLoader laid over the game's jar (launchwrapper 1.5): it finds its own jar by its
#   code source, which launchwrapper makes no file, and stops; with the launcher's
#   tweaker it finds the jar;
# - Forge 1.7 (launchwrapper 1.12, as the launcher gives it): its first builds sort
#   launchwrapper's tweakers while launchwrapper walks them, which Java 8 stops with a
#   ConcurrentModificationException; with the launcher's tweaker after Forge's they
#   are sorted first and the game starts.
set -eu
[ -n "${DISPLAY:-}" ] || exec xvfb-run -a "$0" "$@"
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fetch() {
  curl -fsSL --retry 3 -o "$work/$(basename "$1")" "https://libraries.minecraft.net/$1"
  echo "$2  $work/$(basename "$1")" | sha1sum -c --quiet
}
fetch net/minecraft/launchwrapper/1.5/launchwrapper-1.5.jar 5150b9c2951f0fde987ce9c33496e26add1de224
fetch net/minecraft/launchwrapper/1.6/launchwrapper-1.6.jar 4ea0aca9c022a234ebaf14b51fb119055955fc9d
fetch net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar 111e7bea9c968cdb3d06ef4632bf7ff0824d0f36
fetch org/apache/logging/log4j/log4j-api/2.0-beta9/log4j-api-2.0-beta9.jar 1dd66e68cccd907880229f9e2de1314bd13ff785
fetch org/apache/logging/log4j/log4j-core/2.0-beta9/log4j-core-2.0-beta9.jar 678861ba1b2e1fccb594bb0ca03114bb05da9695
fetch org/ow2/asm/asm-all/4.1/asm-all-4.1.jar 054986e962b88d8660ae4566475658469595ef58
fetch net/sf/jopt-simple/jopt-simple/4.5/jopt-simple-4.5.jar 6065cc95c661255349c1d0756657be17c29a4fd3
mkdir "$work/game" "$work/folder"
# ASM 4.1 reads class files up to Java 7, as the games' own are.
"$JAVA8/bin/javac" -source 1.7 -target 1.7 -nowarn -d "$work/game" "$here"/check/net/minecraft/client/*.java

libs="$work/asm-all-4.1.jar:$work/jopt-simple-4.5.jar:$work/game:$here/legacy-tweaker.jar"
run() {
  (cd "$work" && "$JAVA8/bin/java" -Djava.awt.headless=true -cp "$work/launchwrapper-1.5.jar:$libs" \
    net.minecraft.launchwrapper.Launch Player token --gameDir "$work/folder" "$@" 2>&1) | grep '^game thread folder: ' || true
}
mojang=$(run)
ours=$(run --tweakClass to.fenek.legacy.LegacyTweaker)
echo "Mojang's tweaker: ${mojang#game thread folder: }"
echo "the launcher's tweaker: ${ours#game thread folder: }"
[ "$mojang" = "game thread folder: null" ]
[ "$ours" = "game thread folder: $work/folder" ]

# The sounds: the oldest games ask Mojang's dead list for them, and get none;
# the launcher's tweaker lists the files on disk and points the game's address at it,
# and the S3 address at a file that is not there, so the game takes its files at once.
mkdir -p "$work/folder/resources/sound/step" "$work/folder/resources/icons"
printf 'ogg' > "$work/folder/resources/sound/step/grass1.ogg"
printf 'png' > "$work/folder/resources/icons/icon.png"
addresses() {
  (cd "$work" && "$JAVA8/bin/java" -Djava.awt.headless=true -cp "$work/launchwrapper-1.5.jar:$libs" \
    net.minecraft.launchwrapper.Launch Player token --gameDir "$work/folder" "$@" 2>&1) | grep '^resource ' || true
}
mojang=$(addresses)
ours=$(addresses --tweakClass to.fenek.legacy.LegacyTweaker)
echo "Sounds, Mojang's tweaker: $(echo $mojang)"
echo "Sounds, the launcher's tweaker: $(echo $ours)"
[ "$mojang" = "resource list: http://www.minecraft.net/resources/
resource store: http://s3.amazonaws.com/MinecraftResources/" ]
list="$work/folder/resources/launcher-resource-list.txt"
case "$ours" in
  "resource list: file:$list
resource store: file:$work/folder/resources/launcher-no-resource-list.xml") ;;
  *) exit 1 ;;
esac
grep -qx 'sound/step/grass1.ogg,3,[0-9]*' "$list"
# Only the folders Mojang's list had.
[ "$(wc -l < "$list")" = 1 ]
[ ! -e "$work/folder/resources/launcher-no-resource-list.xml" ]

# ModLoader laid over a stand-in game's jar: launchwrapper gives its class the class's own
# address as its code source, where ModLoader looks for its jar and stops; the
# launcher's tweaker gives it the jar.
mkdir "$work/modloader" "$work/modloader-classes"
"$JAVA8/bin/javac" -source 1.7 -target 1.7 -nowarn -d "$work/modloader-classes" \
  "$here"/check/modloader/ModLoader.java "$here"/check/modloader/net/minecraft/client/Minecraft.java
(cd "$work/modloader-classes" && "$JAVA8/bin/jar" cf "$work/modloader/game.jar" .)
modloader() {
  (cd "$work" && "$JAVA8/bin/java" -Djava.awt.headless=true \
    -cp "$work/launchwrapper-1.5.jar:$work/asm-all-4.1.jar:$work/jopt-simple-4.5.jar:$work/modloader/game.jar:$here/legacy-tweaker.jar" \
    net.minecraft.launchwrapper.Launch Player token --gameDir "$work/folder" "$@" 2>&1) | grep '^ModLoader ' || true
}
mojang=$(modloader)
ours=$(modloader --tweakClass to.fenek.legacy.LegacyTweaker)
echo "ModLoader, Mojang's tweaker: $mojang"
echo "ModLoader, the launcher's tweaker: $ours"
case "$mojang" in "ModLoader stopped: "*"URI is not hierarchical"*) ;; *) exit 1 ;; esac
[ "$ours" = "ModLoader source: game.jar" ]

# Prints the exit code of a closed stand-in window (137: still running after 20 s and
# killed, since a hanging exit holds off SIGTERM too) and whether the launcher's line
# came. A third argument "hang" makes its exit hang.
closed() {
  code=0
  out=$(cd "$work" && timeout -s KILL 20 "$JAVA8/bin/java" -Dstandin.hang="$([ "${3:-}" = hang ] && echo true || echo false)" \
    -cp "$work/launchwrapper-$1.jar:$libs" \
    net.minecraft.launchwrapper.Launch Player token --gameDir "$work/folder" --tweakClass "$2" 2>&1) || code=$?
  case "$out" in
    *"Launcher: the game window was closed"*) echo "$code said" ;;
    *) echo "$code silent" ;;
  esac
}
for wrapper in 1.5 1.6; do
  for exit in ends hang; do
    mojang=$(closed "$wrapper" net.minecraft.launchwrapper.AlphaVanillaTweaker "$exit")
    ours=$(closed "$wrapper" to.fenek.legacy.AlphaTweaker "$exit")
    echo "launchwrapper $wrapper, window closed, exit $exit: Mojang's tweaker $mojang, the launcher's $ours"
    if [ "$exit" = hang ]; then
      [ "$mojang" = "137 silent" ]
    else
      [ "$mojang" = "1 silent" ]
    fi
    [ "$ours" = "1 said" ]
  done
done

# Stand-ins for Forge 1.7's tweakers and core mod manager.
mkdir "$work/forge"
"$JAVA8/bin/javac" -source 1.7 -target 1.7 -nowarn -cp "$work/launchwrapper-1.12.jar" -d "$work/forge" \
  $(find "$here/check/forge" -name '*.java' | sort)
forge() {
  (cd "$work" && "$JAVA8/bin/java" -Djava.awt.headless=true \
    -cp "$work/launchwrapper-1.12.jar:$work/log4j-api-2.0-beta9.jar:$work/log4j-core-2.0-beta9.jar:$work/forge:$libs" \
    net.minecraft.launchwrapper.Launch Player token --gameDir "$work/folder" \
    --tweakClass cpw.mods.fml.common.launcher.FMLTweaker "$@" 2>&1) || true
}
mojang=$(forge)
ours=$(forge --tweakClass to.fenek.legacy.FmlSortTweaker)
case "$mojang" in
  *ConcurrentModificationException*) echo "Forge 1.7 alone: stops on Java 8" ;;
  *) echo "Forge 1.7 alone: did not stop as expected"; echo "$mojang"; exit 1 ;;
esac
case "$ours" in
  *ConcurrentModificationException*) echo "Forge 1.7 with the launcher's tweaker: still stops"; echo "$ours"; exit 1 ;;
  *"Launcher: Forge's tweakers sorted for Java 8"*"Forge stand-in: terminal tweaker ran"*"game thread folder: "*) echo "Forge 1.7 with the launcher's tweaker: the game starts" ;;
  *) echo "Forge 1.7 with the launcher's tweaker: the game did not start"; echo "$ours"; exit 1 ;;
esac
