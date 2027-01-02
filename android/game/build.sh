#!/usr/bin/env bash
# The game's part of the APK (stage 3c), written into the app's
# source folder before Gradle builds it:
#   - jniLibs/arm64-v8a: the game host (android/game/host), the game's Vulkan
#     (android/game/vulkan) and our GLFW and SDL3 stand-ins (android/game/glfw,
#     android/game/sdl), built here with the pinned NDK, and
#     the engine's libraries (android/engine/build.sh);
#   - assets/game: the Java runtime (android/jre/build.sh) without its programs, LWJGL's
#     jars, ASM for older mod loaders (asm/), the engine's licences (licenses/), the phone lab's check (android/game/check),
#     and files.txt, the list GameFiles.kt checks every copied file against (SHA-256,
#     size, path).
# Both folders are ignored by git (src-tauri/gen/android/app/.gitignore).
#
#   android/game/build.sh <jre-25-android-arm64.tar.xz> <engine-android-arm64.tar.xz> <app/src/main>
# Needs NDK_HOME (build/android-sdk.sh), javac, javap and jar 21 or newer, xz, curl.
set -euo pipefail

jre_archive="${1:?Java runtime archive}"
engine_archive="${2:?engine archive}"
main="${3:?src/main folder of the app}"
here=$(cd "$(dirname "$0")" && pwd)
: "${NDK_HOME:?NDK_HOME is not set (build/android-sdk.sh)}"
toolchain="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
api=26

for archive in "$jre_archive" "$engine_archive"; do
  if [ -f "$archive.sha256" ]; then
    (cd "$(dirname "$archive")" && sha256sum -c --quiet "$(basename "$archive").sha256")
  fi
done

libs="$main/jniLibs/arm64-v8a"
assets="$main/assets/game"
rm -rf "$assets"
mkdir -p "$libs" "$assets/jre" "$assets/lwjgl" "$assets/check"
rm -f "$libs"/libgamehost.so "$libs"/libgamevulkan.so "$libs"/libglfw.so "$libs"/libSDL3.so "$libs"/liblwjgl*.so "$libs"/libopenal.so "$libs"/libmobileglues.so \
  "$libs"/libfreetype.so "$libs"/libshaderc.so "$libs"/libspirv-cross.so \
  "$libs"/libgl4es.so "$libs"/libvkcheck.so "$libs"/libzink.so
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1. The game host.
"$toolchain/bin/aarch64-linux-android$api-clang" -std=c11 -shared -fPIC -O2 \
  -Wall -Wextra -Werror -Wshadow -Wconversion -Wno-sign-conversion \
  -fstack-protector-strong -D_FORTIFY_SOURCE=2 -fvisibility=hidden \
  -Wl,-z,relro,-z,now -Wl,--no-undefined -Wl,--build-id=none \
  -o "$libs/libgamehost.so" "$here/host/gamehost.c" "$here/host/libraries.c" -landroid -llog -ldl
"$toolchain/bin/llvm-strip" --strip-unneeded "$libs/libgamehost.so"
# The game's Vulkan (android/game/vulkan), for both window stand-ins and for LWJGL.
"$toolchain/bin/aarch64-linux-android$api-clang" -std=c11 -shared -fPIC -O2 \
  -Wall -Wextra -Werror -Wshadow -Wconversion -Wno-sign-conversion \
  -fstack-protector-strong -D_FORTIFY_SOURCE=2 -fvisibility=hidden \
  -Wl,-z,relro,-z,now -Wl,--no-undefined -Wl,--build-id=none \
  -Wl,-soname,libgamevulkan.so \
  -o "$libs/libgamevulkan.so" "$here/vulkan/gamevulkan.c" -L"$libs" -lgamehost -landroid -llog -ldl
"$toolchain/bin/llvm-strip" --strip-unneeded "$libs/libgamevulkan.so"
# Our GLFW stand-in (android/game/glfw), which the game's LWJGL loads as libglfw.so.
"$toolchain/bin/aarch64-linux-android$api-clang" -std=c11 -shared -fPIC -O2 \
  -Wall -Wextra -Werror -Wshadow -Wconversion -Wno-sign-conversion \
  -fstack-protector-strong -D_FORTIFY_SOURCE=2 -fvisibility=hidden \
  -Wl,-z,relro,-z,now -Wl,--no-undefined -Wl,--build-id=none \
  -o "$libs/libglfw.so" "$here/glfw/glfw.c" -L"$libs" -lgamehost -lgamevulkan -landroid -llog -ldl
"$toolchain/bin/llvm-strip" --strip-unneeded "$libs/libglfw.so"
# The OpenGL library LWJGL is given for zink (android/game/zink, stage 8): it hands
# over the functions of our Mesa, which is downloaded, never in the APK.
"$toolchain/bin/aarch64-linux-android$api-clang" -std=c11 -shared -fPIC -O2 \
  -Wall -Wextra -Werror -Wshadow -Wconversion -Wno-sign-conversion \
  -fstack-protector-strong -D_FORTIFY_SOURCE=2 -fvisibility=hidden \
  -Wl,-z,relro,-z,now -Wl,--no-undefined -Wl,--build-id=none \
  -o "$libs/libzink.so" "$here/zink/zink.c" -ldl
"$toolchain/bin/llvm-strip" --strip-unneeded "$libs/libzink.so"
# What the phone's Vulkan driver offers (android/game/vkcheck), read once by the
# launcher's own process before a 26.2+ game picks how it draws.
"$toolchain/bin/aarch64-linux-android$api-clang" -std=c11 -shared -fPIC -O2 \
  -Wall -Wextra -Werror -Wshadow -Wconversion -Wno-sign-conversion \
  -fstack-protector-strong -D_FORTIFY_SOURCE=2 -fvisibility=hidden \
  -Wl,-z,relro,-z,now -Wl,--no-undefined -Wl,--build-id=none \
  -o "$libs/libvkcheck.so" "$here/vkcheck/vkcheck.c" -ldl
"$toolchain/bin/llvm-strip" --strip-unneeded "$libs/libvkcheck.so"

# 2. The engine: its libraries beside the app's own, LWJGL's jars as files.
mkdir -p "$work/engine"
tar -xJf "$engine_archive" -C "$work/engine"
cp "$work/engine"/lib/*.so "$libs/"
cp "$work/engine"/lwjgl/*.jar "$assets/lwjgl/"
# The same jars as they are, multi-release, for the downloaded Javas 8, 17 and 21
# each Java takes the classes of its own version from them, as on a computer
# (Java 8 the base ones, which must all load there).
mkdir -p "$assets/lwjgl-mr"
cp "$work/engine"/lwjgl/*.jar "$assets/lwjgl-mr/"
java "$here/check/ClassMajors.java" 52 "$assets"/lwjgl-mr/*.jar || {
  echo "::error::the engine's LWJGL has classes Java 8 cannot load" >&2
  exit 1
}
# Nothing above Java 21 in them, the newest Java that reads lwjgl-mr. An old Fabric Loader
# (1.17 to 1.19 packs) reads every class on the class path, versioned ones too, and its ASM
# stops at lwjgl.jar's Java 25 classes before the game starts. Forge's and NeoForge's jar
# reader on Java 17 or 21 cannot read its Java 25 module description and names the jar by its
# file, so no module org.lwjgl is left for the other LWJGL modules.
java "$here/check/OlderVersions.java" 21 "$assets"/lwjgl-mr/*.jar
for jar in "$assets"/lwjgl-mr/*.jar; do
  mr_files="$(jar --list --file "$jar")"
  if grep -qE '^META-INF/versions/(2[2-9]|[3-9][0-9]|[0-9]{3,})/' <<<"$mr_files"; then
    echo "::error::lwjgl-mr/$(basename "$jar") has files for a Java above 21" >&2
    exit 1
  fi
done
if [ "$(jar --list --file "$assets/lwjgl-mr/lwjgl.jar" | grep -cx 'META-INF/versions/11/module-info.class')" != 1 ]; then
  echo "::error::lwjgl-mr/lwjgl.jar must describe module org.lwjgl for Java 11 to 21" >&2
  exit 1
fi
# LWJGL's jars as plain jars for Java 25 (stage 13): a mod loader's module layer
# (NeoForge, Forge) takes them as modules, and its jar reader neither sees the packages
# that live only in META-INF/versions/<n> (LWJGL's FFM classes) nor reads a Java 25
# module-info.class (Forge's ASM). So each jar takes its versioned classes up to 25 into
# its root and loses module-info.class, and names its module in the manifest
# (lwjgl-glfw.jar: org.lwjgl.glfw), as an automatic module. On a classpath (the other
# games) the classes the runtime picks are the same.
flatten_jar() { # <jar>
  local jar dir manifest name version
  jar="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
  dir=$(mktemp -d "$work/flat.XXXXXX")
  manifest="$dir.MF"
  (cd "$dir" && jar --extract --file "$jar")
  if [ -d "$dir/META-INF/versions" ]; then
    for version in $(ls "$dir/META-INF/versions" | sort -n); do
      case "$version" in *[!0-9]*) echo "::error::$(basename "$jar") has versions/$version" >&2; exit 1 ;; esac
      if [ "$version" -le 25 ]; then cp -R "$dir/META-INF/versions/$version/." "$dir/"; fi
    done
    rm -rf "$dir/META-INF/versions"
  fi
  rm -f "$dir/module-info.class" "$dir"/META-INF/*.SF "$dir"/META-INF/*.RSA "$dir"/META-INF/*.EC
  name=$(basename "$jar" .jar)
  # The manifest's main section without the two headers this changes.
  awk '/^\r?$/ { exit } !/^(Multi-Release|Automatic-Module-Name):/' "$dir/META-INF/MANIFEST.MF" |
    tr -d '\r' > "$manifest"
  echo "Automatic-Module-Name: org.${name//-/.}" >> "$manifest"
  rm -f "$dir/META-INF/MANIFEST.MF" "$jar"
  jar --create --file "$jar" --manifest "$manifest" -C "$dir" .
  rm -rf "$dir" "$manifest"
}
for jar in "$assets/lwjgl"/*.jar; do flatten_jar "$jar"; done
if [ "$(jar --list --file "$assets/lwjgl/lwjgl.jar" | grep -c -e '^module-info.class$' -e '^META-INF/versions/')" != 0 ]; then
  echo "::error::lwjgl.jar is still a multi-release or module jar" >&2
  exit 1
fi
# ASM for a mod loader's older ASM (stage 13): Forge 1.21.4 brings ASM 9.7, which
# cannot read Java 25's own classes (class file 69), and its Mixin reads them. The game
# process puts these in place of an ASM older than 9.8 (GameActivity.kt, asm/). From
# Maven Central, each checked against its SHA-256 here.
ASM_VERSION=9.11.1
ASM_JARS=(
  "asm ae4e6e10d59d0a1500317764b21881ad883f8550e33c66e6142f7032c6fb566c"
  "asm-tree 2b15c3c1b288a9fad3bb2cd6d988ba9521554914ed1f2a2029141fa3f483154a"
  "asm-util 23fdffacdfc38f447cbd8b80e058f462451fa5d4709e437067d530fa6513579d"
  "asm-commons 6a5095ec53726156a78b2cd2efd45bc4e877754eca7c234f61224a53d6bfa661"
  "asm-analysis 3a91769287d0a186333d6e384e5d4eec37e4b8f705dcf920ff4aea4cc452fac2"
)
mkdir -p "$assets/asm"
for entry in "${ASM_JARS[@]}"; do
  read -r artifact sha256 <<< "$entry"
  url="https://repo.maven.apache.org/maven2/org/ow2/asm/$artifact/$ASM_VERSION/$artifact-$ASM_VERSION.jar"
  curl -fsSL --retry 4 --retry-delay 5 --proto '=https' -o "$work/$artifact.jar" "$url"
  echo "$sha256  $work/$artifact.jar" | sha256sum -c --quiet -
  mv "$work/$artifact.jar" "$assets/asm/$artifact.jar"
done
# On Java 8: Forge 1.7.10 brings asm-all 4.x, which cannot read Java 8's class
# files (the engine's LWJGL), and Forge's transformers read them. The game process puts
# asm-all 5.0.4, the first that reads them and still the same library, in place of an
# asm-all older than 5 (GameLaunch.olderAsmAll), as the other phone launchers do.
ASM_ALL_VERSION=5.0.4
ASM_ALL_SHA256=f2f3a7e41674226013ba35dc6bdcb39c2cf6bf0baf7d367b94d8b91846136446
curl -fsSL --retry 4 --retry-delay 5 --proto '=https' -o "$work/asm-all.jar" \
  "https://repo.maven.apache.org/maven2/org/ow2/asm/asm-all/$ASM_ALL_VERSION/asm-all-$ASM_ALL_VERSION.jar"
echo "$ASM_ALL_SHA256  $work/asm-all.jar" | sha256sum -c --quiet -
mkdir -p "$assets/asm8"
mv "$work/asm-all.jar" "$assets/asm8/asm-all.jar"
# Java 8's LWJGL classes are called the Java 8 way (check/Java8Buffers.java): the engine
# compiles LWJGL with JDK 25 alone, which binds `buffer.position(n)` and its kin to methods
# Java 8 does not have. With ASM from just above.
java -cp "$assets/asm/asm.jar" "$here/check/Java8Buffers.java" "$assets"/lwjgl-mr/*.jar
javap -cp "$assets/lwjgl-mr/lwjgl-openal.jar" org.lwjgl.openal.ALC10 |
  grep 'org.lwjgl.openal.ALCcontext alcGetCurrentContext()' >/dev/null || {
  echo "::error::lwjgl-mr's ALC10 has no alcGetCurrentContext of LWJGL 2" >&2
  exit 1
}

# Their licences and where each came from (the Java runtime's are in jre/legal).
cp -R "$work/engine/licenses" "$assets/licenses"
cp "$work/engine/versions.txt" "$assets/licenses/versions.txt"
mkdir -p "$assets/licenses/asm"
cp "$here/licenses/asm/LICENSE.txt" "$assets/licenses/asm/LICENSE.txt"
# Of the libraries a phone downloads for its mods (android/mod-libraries/build.sh).
for part in zstd zstd-jni sqlite-jdbc; do
  mkdir -p "$assets/licenses/$part"
  cp "$here/licenses/$part/LICENSE.txt" "$assets/licenses/$part/LICENSE.txt"
done
for entry in "${ASM_JARS[@]}"; do
  read -r artifact sha256 <<< "$entry"
  echo "asm org.ow2.asm:$artifact:$ASM_VERSION sha256:$sha256" >> "$assets/licenses/versions.txt"
done
echo "asm org.ow2.asm:asm-all:$ASM_ALL_VERSION sha256:$ASM_ALL_SHA256" >> "$assets/licenses/versions.txt"
for so in "$libs"/*.so; do
  case "$(basename "$so")" in
    lib*.so) ;;
    *) echo "::error::$(basename "$so") is not named lib*.so" >&2; exit 1 ;;
  esac
done

# Our SDL3 stand-in (android/game/sdl), which the game's LWJGL loads as libSDL3.so for
# Minecraft 26.x. LWJGL looks up every function of an SDL header when the game first
# touches it, so each function the engine's lwjgl-sdl jar names and sdl.c does not write
# comes as a stub that fails (sdl_missing in sdl.c).
sdl_jar="$work/engine/lwjgl/lwjgl-sdl.jar"
test -f "$sdl_jar" || { echo "::error::the engine has no lwjgl-sdl.jar" >&2; exit 1; }
cc="$toolchain/bin/aarch64-linux-android$api-clang"
sdl_flags=(-std=c11 -fPIC -O2 -Wall -Wextra -Werror -Wshadow -Wconversion -Wno-sign-conversion
  -fstack-protector-strong -D_FORTIFY_SOURCE=2 -fvisibility=hidden)
"$cc" "${sdl_flags[@]}" -c -o "$work/sdl.o" "$here/sdl/sdl.c"
mapfile -t sdl_classes < <(jar --list --file "$sdl_jar" |
  grep -E '^org/lwjgl/sdl/SDL[A-Za-z0-9]*\$Functions\.class$' | sed 's#/#.#g; s#\.class$##')
javap -c -p -cp "$sdl_jar" "${sdl_classes[@]}" | grep -oE '// String SDL_[A-Za-z0-9_]+$' |
  awk '{print $3}' | LC_ALL=C sort -u > "$work/sdl-functions.txt"
if [ "$(wc -l < "$work/sdl-functions.txt")" -lt 500 ] ||
  grep -qvE '^SDL_[A-Za-z0-9_]{1,80}$' "$work/sdl-functions.txt"; then
  echo "::error::the SDL functions of lwjgl-sdl.jar did not read right" >&2
  exit 1
fi
"$toolchain/bin/llvm-nm" --defined-only --extern-only --format=just-symbols "$work/sdl.o" |
  LC_ALL=C sort -u > "$work/sdl-written.txt"
{
  echo '#include <stdint.h>'
  echo 'uintptr_t sdl_missing(const char *name);'
  echo '#define STUB(name) __attribute__((visibility("default"))) uintptr_t name(void); \'
  echo '  uintptr_t name(void) { return sdl_missing(#name); }'
  LC_ALL=C comm -23 "$work/sdl-functions.txt" "$work/sdl-written.txt" | sed 's/.*/STUB(&)/'
} > "$work/sdl-stubs.c"
"$cc" "${sdl_flags[@]}" -shared -Wl,-z,relro,-z,now -Wl,--no-undefined -Wl,--build-id=none \
  -Wl,-soname,libSDL3.so -o "$libs/libSDL3.so" "$work/sdl.o" "$work/sdl-stubs.c" \
  -L"$libs" -lgamehost -lgamevulkan -landroid -llog -ldl
"$toolchain/bin/llvm-strip" --strip-unneeded "$libs/libSDL3.so"
"$toolchain/bin/llvm-nm" -D --defined-only --format=just-symbols "$libs/libSDL3.so" |
  LC_ALL=C sort -u > "$work/sdl-exported.txt"
if LC_ALL=C comm -23 "$work/sdl-functions.txt" "$work/sdl-exported.txt" | grep . >/dev/null; then
  echo "::error::libSDL3.so misses functions LWJGL looks up" >&2
  exit 1
fi
echo "SDL3 stand-in: $(LC_ALL=C comm -12 "$work/sdl-functions.txt" "$work/sdl-written.txt" | wc -l) of $(wc -l < "$work/sdl-functions.txt") functions written, the rest stubs"

# 3. The Java runtime, without bin/: the app never runs a program of it (Android does not
# let an app run files from its own folder), the game host loads lib/server/libjvm.so.
tar -xJf "$jre_archive" -C "$assets/jre" --exclude='./bin' --exclude='./bin/*'
# Its source in the list: android/jre/build.sh's pins for this major and the patch beside
# them, which the archive is built from (its cache is keyed by android/jre).
major=$(basename "$jre_archive" | sed -n 's/^jre-\([0-9][0-9]*\)-.*/\1/p')
pins=$(awk -v m="  $major)" '$0 == m { f = 1; next } f && /;;/ { exit } f' "$here/../jre/build.sh")
jre_repo=$(sed -n 's/^ *repo=//p' <<< "$pins")
jre_tag=$(sed -n 's/^ *tag=//p' <<< "$pins")
jre_commit=$(sed -n 's/^ *commit=//p' <<< "$pins")
[ -n "$jre_repo" ] && [ -n "$jre_tag" ] && [ -n "$jre_commit" ] && [ -f "$here/../jre/$major/android.diff" ] || {
  echo "::error::no pinned source for the Java runtime $major" >&2
  exit 1
}
echo "openjdk $jre_tag $jre_repo $jre_commit patch:android/jre/$major/android.diff:sha256:$(sha256sum "$here/../jre/$major/android.diff" | cut -d' ' -f1)" \
  >> "$assets/licenses/versions.txt"
test -f "$assets/jre/lib/server/libjvm.so"
test -f "$assets/jre/lib/modules"

# 4. The phone lab's check, against the engine's jars.
mkdir -p "$work/check"
javac --release 21 -cp "$assets/lwjgl/*" -d "$work/check" "$here/check/GameCheck.java"
jar --create --date=1980-01-01T00:00:02Z --file "$assets/check/game-check.jar" -C "$work/check" .

# The system's own EGL and OpenGL ES are opened by bare name (glfw.c, gl4es), and the
# APK's library folder comes first in that search: none of ours may carry their names.
if compgen -G "$libs/libEGL*.so" >/dev/null || compgen -G "$libs/libGLESv*.so" >/dev/null || [ -e "$libs/libGL.so" ]; then
  echo "::error::jniLibs carries a library named like the system's EGL or OpenGL ES" >&2
  exit 1
fi

# Java's logical fonts on the phone's own (GameActivity.kt).
cp "$here/fontconfig.properties" "$assets/fontconfig.properties"

# 5. The list. Paths as GameFiles.kt takes them: plain names, no "..", no hidden files.
find "$assets" -type l | grep . >/dev/null && { echo "::error::assets/game has links" >&2; exit 1; }
(
  cd "$assets"
  find . -type f ! -name files.txt -printf '%P\n' | LC_ALL=C sort | while IFS= read -r path; do
    if ! [[ "$path" =~ ^[A-Za-z0-9_+-][A-Za-z0-9._+-]*(/[A-Za-z0-9_+-][A-Za-z0-9._+-]*)*$ ]]; then
      echo "::error::assets/game/$path has a name GameFiles.kt does not take" >&2
      exit 1
    fi
    printf '%s %s %s\n' "$(sha256sum "$path" | cut -d' ' -f1)" "$(stat -c %s "$path")" "$path"
  done
) > "$work/files.txt"
mv "$work/files.txt" "$assets/files.txt"
count=$(wc -l < "$assets/files.txt")
bytes=$(awk '{ s += $2 } END { print s }' "$assets/files.txt")
echo "Game files: $count files, $bytes bytes; libraries:"
ls -l "$libs" | awk 'NF > 5 {print $5, $NF}'
