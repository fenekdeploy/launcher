#!/usr/bin/env bash
# Builds the native libraries that mods carry for computers only
# for Android, from the sources of the same versions:
# one script for each batch, mods-1.sh, mods-2.sh and so on, named after the folder the
# batch is published as. A published batch never changes: what it builds stays the same, and
# new libraries make the next one.
#   android/mod-libraries/build.sh <batch> <work folder> <out folder>
# Needs: the pinned NDK in NDK_HOME (build/android-sdk.sh), a JDK of 17 or newer in
# JAVA_HOME, cmake, ninja, curl, git, unzip, perl. The sources come only from the addresses
# below, at their SHA-256 or commit. The same sources give
# the same bytes in any folder. Writes <out>/lib….so and <out>/SHA256SUMS.
set -euo pipefail

batch="${1:?a batch, like mods-1}"
work="${2:?work folder}"
out="${3:?out folder}"
here=$(cd "$(dirname "$0")" && pwd)
[ -f "$here/$batch.sh" ] || { echo "build.sh: no batch $batch" >&2; exit 1; }
: "${NDK_HOME:?the NDK (build/android-sdk.sh)}"
: "${JAVA_HOME:?a JDK of 17 or newer}"
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS
bin="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"

rm -rf "$work" "$out"
mkdir -p "$work" "$out"
work=$(cd "$work" && pwd)
out=$(cd "$out" && pwd)

# The same Android as the game host (android/game/build.sh), and pages of 16 KB.
flags=(-fPIC -fstack-protector-strong -ffile-prefix-map="$work"=.)
link=(-shared -Wl,--no-undefined -Wl,-z,max-page-size=16384 -Wl,-z,relro,-z,now
  -Wl,--build-id=none -Wl,-s)
cc=("$bin/aarch64-linux-android26-clang" "${flags[@]}" "${link[@]}")

fetch() { # <file> <sha256> <address>
  curl -sSfL --retry 4 -o "$work/$1" "$3"
  echo "$2  $work/$1" | sha256sum -c --quiet
}

checkout() { # <folder> <commit> <repository>
  git init -q "$1"
  git -C "$1" fetch -q --depth 1 "$3" "$2"
  git -C "$1" -c advice.detachedHead=false checkout -q FETCH_HEAD
  [ "$(git -C "$1" rev-parse HEAD)" = "$2" ]
}

maven() { # <sha256> <path under Maven Central>
  fetch "jars/$(basename "$2")" "$1" "https://repo1.maven.org/maven2/$2"
}
mkdir "$work/jars"

# The licences of a library's parts go with it, in a section of the file itself: a library
# the server adds later has no new launcher to carry them.
notices() { # <library> <licence file>...
  local library="$out/$1" file
  shift
  for file in "$@"; do
    printf '==== %s ====\n' "${file#"$work/"}"
    tr -d '\r' < "$file"
    echo
  done > "$work/notices"
  "$bin/llvm-objcopy" --add-section .licenses="$work/notices" "$library"
}

# The licence the APK carries (android/game/licenses) is the one of what is built.
licence() { # <part> <file of the sources>
  tr -d '\r' < "$2" | cmp "$here/../game/licenses/$1/LICENSE.txt" -
}

# A mod renames a library's package, and with it the names Java looks the functions up by.
renamed() { # <folder> <package/path> <new/path> <Java_name> <Java_new_name>
  grep -rlE "$2|$4" --include='*.[ch]' "$1" | xargs sed -i "s#$4#$5#g; s#$2#$3#g"
}

# ---------------------------------------------------------------- zstd-jni (BSD-2-Clause)

zstd() { # <version> <commit> <sha256> [the package's path in the mod] [its library's mark]
  local files src="$work/zstd-jni-$2/src/main/native" name="libzstd-jni${5:-}-$1.so"
  if [ ! -e "$work/zstd-$1.tar.gz" ]; then fetch "zstd-$1.tar.gz" "$3" "https://codeload.github.com/luben/zstd-jni/tar.gz/$2"; fi
  rm -rf "$work/zstd-jni-$2"
  tar -xzf "$work/zstd-$1.tar.gz" -C "$work"
  licence zstd-jni "$work/zstd-jni-$2/LICENSE"
  licence zstd "$src/LICENSE"
  if [ -n "${4:-}" ]; then
    renamed "$src" com/github/luben/zstd "$4" Java_com_github_luben_zstd "Java_${4//\//_}"
  fi
  # Without the formats of zstd before 1.0.
  find "$src" -name '*.c' ! -path '*/legacy/*' | LC_ALL=C sort > "$work/files-$1"
  mapfile -t files < "$work/files-$1"
  "${cc[@]}" -O3 -DNDEBUG -DZSTD_MULTITHREAD=1 -DZSTD_LEGACY_SUPPORT=0 \
    -I"$src" -I"$src/common" -o "$out/$name" "${files[@]}"
}

# ------------------------- imgui-java (Apache-2.0), Dear ImGui and its extensions (MIT)

maven 1cc95851399693904f2da171102c5a5796616143c8351c9fe3fabc33fc7d2d22 com/badlogicgames/gdx/gdx-jnigen/2.5.2/gdx-jnigen-2.5.2.jar
maven df81f23cfd6785c52d35e108eeaa3930f559d4d2770a6102e75ca7bfa6f9f27a com/badlogicgames/gdx/gdx-jnigen-loader/2.5.2/gdx-jnigen-loader-2.5.2.jar
maven 6781985e2b17142bd07e1a7be59b793485cb026b37667377d16610ae98148b6e com/github/javaparser/javaparser-core/3.14.14/javaparser-core-3.14.14.jar

freetype() { # <the sources' archive>
  echo "5c3a8e78f7b24c20b25b54ee575d6daa40007a5f4eea2845861c3409b3021747  $1" | sha256sum -c --quiet
  mkdir "$work/freetype"
  tar -xzf "$1" -C "$work/freetype" --strip-components=1
  (cd "$work/freetype" && CC="$bin/aarch64-linux-android26-clang" AR="$bin/llvm-ar" \
    RANLIB="$bin/llvm-ranlib" CFLAGS="-O2 ${flags[*]}" ./configure -q \
    --host=aarch64-linux-android --enable-static --disable-shared --without-zlib \
    --without-bzip2 --without-png --without-harfbuzz --without-brotli &&
    make -s -j"$(nproc)") > "$work/freetype.log" 2>&1 ||
    { tail -20 "$work/freetype.log" >&2; exit 1; }
}

# As imgui-java's own task GenerateLibs builds it (buildSrc), whose sources each part of
# `parts` comes from at the commit imgui-java names.
imgui() { # <library's mark> <commit> <package's path in the mod> <part=commit>...
  local mark="$1" commit="$2" package="$3" part folder repo
  shift 3
  local src="$work/$mark" jni="$work/$mark-jni" java="$work/$mark/imgui-binding/src/generated/java"
  checkout "$src" "$commit" https://github.com/Moulberry/imgui-java
  [ -d "$java" ] || java="$src/imgui-binding/src/main/java"
  mkdir -p "$jni/misc/freetype" "$jni/dirent" "$work/$mark-classes" "$work/$mark-o"
  for part in "$@"; do
    folder="$src/include/${part%%=*}"
    repo=$(git -C "$src" config -f .gitmodules "submodule.include/${part%%=*}.url")
    rm -rf "$folder"
    checkout "$folder" "${part#*=}" "$repo"
    [ "$(git -C "$src" ls-tree HEAD "include/${part%%=*}" | cut -d' ' -f3 | cut -f1)" = "${part#*=}" ]
  done
  if [ -d "$src/patches" ]; then
    git -C "$src/include/imgui-node-editor" apply "$src"/patches/imgui-node-editor-*.patch
  fi
  # Older ones draw fonts with stb_truetype alone.
  local fonts=() fonts_notice=() freetype="$src/vendor/freetype-2.13.3.tar.gz"
  if [ -f "$freetype" ]; then
    [ -d "$work/freetype" ] || freetype "$freetype"
    fonts=("$work/freetype/objs/.libs/libfreetype.a")
    fonts_notice=("$work/freetype/docs/FTL.TXT")
  fi
  # The mod's package, in the Java that names the functions and in the C++ that calls back.
  if ! [ -d "$java/$package" ]; then
    mv "$java/imgui" "$work/$mark-package"
    mkdir -p "$java/$(dirname "$package")"
    mv "$work/$mark-package" "$java/$package"
    grep -rlE 'imgui[./;]' "$java" "$src/imgui-binding/src/main/native" |
      PACKAGE="$package" xargs perl -pi -e 's#(?<![\w./])((?:\(?L)?)imgui([./])(?=[A-Za-z])(?!h\b)#
        my ($before, $dot) = ($1, $2); $before . join($dot, split("/", $ENV{PACKAGE})) . $dot#gex;
        s#^package imgui;#"package " . join(".", split("/", $ENV{PACKAGE})) . ";"#e'
  fi
  find "$java" -name '*.java' > "$work/$mark-java"
  "$JAVA_HOME/bin/javac" -nowarn -proc:none -d "$work/$mark-classes" @"$work/$mark-java" 2> "$work/javac.log" ||
    { cat "$work/javac.log" >&2; exit 1; }
  "$JAVA_HOME/bin/java" -cp "$work/jars/*" "$here/Jni.java" "$java" "$work/$mark-classes" "$jni" > "$work/jnigen.log" 2>&1 ||
    { cat "$work/jnigen.log" >&2; exit 1; }
  for part in imgui imnodes imgui-node-editor imguizmo implot imgui_club/imgui_memory_editor imgui-knobs; do
    [ -d "$src/include/$part" ] || continue
    find "$src/include/$part" -maxdepth 1 \( -name '*.h' -o -name '*.cpp' -o -name '*.inl' \) -exec cp {} "$jni/" \;
  done
  cp "$src"/imgui-binding/src/main/native/* "$jni/"
  if [ -f "$src/include/ImGuiColorTextEdit/TextEditor.h" ]; then
    cp "$src"/include/ImGuiColorTextEdit/TextEditor.{h,cpp} "$jni/"
  fi
  if [ -f "$src/include/ImGuiFileDialog/ImGuiFileDialog.h" ]; then
    cp "$src"/include/ImGuiFileDialog/*.{h,cpp} "$jni/"
    cp "$src"/include/ImGuiFileDialog/dirent/dirent.h "$jni/dirent/"
  fi
  if [ "${#fonts[@]}" != 0 ]; then
    cp "$src"/include/imgui/misc/freetype/*.{h,cpp} "$jni/misc/freetype/"
    sed -i 's|//#define IMGUI_ENABLE_FREETYPE|#define IMGUI_ENABLE_FREETYPE|' "$jni/imconfig.h"
    sed -i 's|ImGuiFreeType::GetFontLoader()|ImFontAtlasGetFontLoaderForStbTruetype()|
      s|ImGuiFreeType::GetBuilderForFreeType()|ImFontAtlasGetBuilderForStbTruetype()|' "$jni/imgui_draw.cpp"
  fi
  (cd "$jni" && find . -name '*.cpp' | LC_ALL=C sort | xargs -P "$(nproc)" -I{} sh -c '
    file=$1; objects=$2; shift 2
    "$@" -c "$file" -o "$objects/$(basename "$file" .cpp).o"' sh {} "$work/$mark-o" \
    "$bin/aarch64-linux-android26-clang++" -O2 -w -std=c++17 "${flags[@]}" \
    -DJNI_VERSION_1_8=0x00010008 -I. -Ijni-headers -I"$work/freetype/include")
  "$bin/aarch64-linux-android26-clang++" "${link[@]}" -static-libstdc++ \
    -o "$out/libimgui-$mark-java64.so" "$work/$mark-o"/*.o "${fonts[@]}" -llog
  mapfile -t notes < <(find "$src/LICENSE" "$src"/include/*/LICENSE* "${fonts_notice[@]}" | LC_ALL=C sort)
  notices "libimgui-$mark-java64.so" "${notes[@]}"
}

# ------------------------------------------------ physx-jni (MIT), PhysX (BSD-3-Clause)

# The C++ between Java and PhysX comes from physx-jni's .idl files, by the version of its own
# generator that the mod's file was made with.
physx() { # <library> <PhysX's sources> <physx-jni's> <webidl-util's version> <platform> [notice]
  local jar jars=() util
  case "$4" in
    0.9.0) util=3202874ea4d47f16915809930b12accdcb336cd1d216292d2aa1d56e32fc4c3e ;;
    0.8.2) util=022452d5f028fe73d9393d1511139e1fe17d74dc222abc019d0173d02f6d13ed ;;
  esac
  maven fb169596659a518357c4b2c16f43dc75ab1c4980565ed4b4a317a050e5e39006 org/jetbrains/kotlin/kotlin-stdlib/2.0.20/kotlin-stdlib-2.0.20.jar
  maven ad89c2892235e670f222d819cb3d81188143cb19a05b59df9889ae4269f5c70a org/jetbrains/kotlinx/kotlinx-coroutines-core-jvm/1.9.0/kotlinx-coroutines-core-jvm-1.9.0.jar
  maven "$util" "de/fabmax/webidl-util/$4/webidl-util-$4.jar"
  for jar in kotlin-stdlib-2.0.20 kotlinx-coroutines-core-jvm-1.9.0 "webidl-util-$4"; do
    jars+=("$work/jars/$jar.jar")
  done
  "$JAVA_HOME/bin/java" -cp "$(IFS=: && echo "${jars[*]}")" "$here/Glue.java" \
    "$3/physx-jni/src/main/webidl" "$2/source/webidlbindings/src/jni" "$5" \
    > "$work/glue.log" 2>&1 || { cat "$work/glue.log" >&2; exit 1; }
  # Android's JNI takes the thread's place for its environment under its own type.
  sed -i 's/AsDaemon((void\*\*) &env/AsDaemon(\&env/' "$2/source/webidlbindings/src/jni/PhysXJniGlue.h"
  rm -rf "$work/physx"
  # The options of the project's own preset (buildtools/presets/public/jni-android-arm64-v8a.xml).
  (cmake -S "$2/compiler/public" -B "$work/physx" -G Ninja --no-warn-unused-cli \
    -DCMAKE_TOOLCHAIN_FILE="$NDK_HOME/build/cmake/android.toolchain.cmake" \
    -DANDROID_STL=c++_static -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-26 \
    -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON -DCMAKE_BUILD_TYPE=release \
    -DTARGET_BUILD_PLATFORM=jni-android -DPHYSX_ROOT_DIR="$2" -DPX_OUTPUT_ARCH=arm \
    -DPX_OUTPUT_LIB_DIR="$work/physx" -DPX_OUTPUT_BIN_DIR="$work/physx" \
    -DPX_GENERATE_STATIC_LIBRARIES=TRUE -DCMAKE_INSTALL_PREFIX="$work/physx/install" \
    -DCMAKE_CXX_FLAGS="${flags[*]}" -DCMAKE_SHARED_LINKER_FLAGS="${link[*]:1}" &&
    ninja -C "$work/physx" PhysXJniBindings) > "$work/physx.log" 2>&1 ||
    { tail -30 "$work/physx.log" >&2; exit 1; }
  "$bin/llvm-strip" -o "$out/$1" "$work/physx/bin/jni-android.aarch64/release/libPhysXJniBindings_64.so"
  notices "$1" "$3/LICENSE" "${@:6}"
}

# ---------------------------------------------------- JNA (Apache-2.0) with libffi (MIT)

# JNA's native side for the JNA of an older game, with
# the defines of android/engine/build.sh, which builds the APK's for the newest.
jna() { # <commit> <version of its native API> <its Java functions>
  local src="$work/jna" classes numbers i
  checkout "$src" "$1" https://github.com/java-native-access/jna
  IFS=. read -ra numbers <<< "$2"
  for i in "0 major" "1 minor" "2 revision"; do
    grep -qF "<property name=\"jni.${i#* }\" value=\"${numbers[${i% *}]}\"/>" \
      "$src/common.xml" "$src/build.xml" 2> /dev/null ||
      { echo "build.sh: this JNA has no native API $2" >&2; exit 1; }
  done
  fetch libffi.tar.gz 7da3e2d9a171eb0a038f592ecad3ff2bb2550f3496d87b3b29ad0cf4430c0db4 \
    https://github.com/libffi/libffi/releases/download/v3.8.0/libffi-3.8.0.tar.gz
  mkdir "$work/libffi" "$work/jna-headers" "$work/jna-classes"
  tar -xzf "$work/libffi.tar.gz" -C "$work/libffi" --strip-components=1
  (cd "$work/libffi" && CC="$bin/aarch64-linux-android26-clang" \
    CXX="$bin/aarch64-linux-android26-clang++" AR="$bin/llvm-ar" RANLIB="$bin/llvm-ranlib" \
    CFLAGS="-O2 ${flags[*]}" ./configure -q --host=aarch64-linux-android \
    --prefix="$work/ffi" --enable-static --disable-shared --disable-multi-os-directory \
    --disable-docs && make -s -j"$(nproc)" && make -s install) > "$work/libffi.log" 2>&1 ||
    { tail -20 "$work/libffi.log" >&2; exit 1; }
  # javac writes a header only for a class with native code or a constant marked for it,
  # which 4.4.0 has not.
  classes=("$src"/src/com/sun/jna/{Native,Function,win32/DLLCallback}.java)
  grep -q 'annotation\.Native' "${classes[1]}" ||
    sed -i -E 's/^( *)((public static final )?int (MAX_NARGS|DLL_FPTRS) *=)/\1@java.lang.annotation.Native \2/' "${classes[@]}"
  "$JAVA_HOME/bin/javac" -encoding UTF-8 -nowarn -proc:none -sourcepath "$src/src" \
    -h "$work/jna-headers" -d "$work/jna-classes" "${classes[@]}" 2> "$work/javac.log" ||
    { cat "$work/javac.log" >&2; exit 1; }
  "${cc[@]}" -O2 -w -fno-omit-frame-pointer -fno-strict-aliasing -funwind-tables \
    -fno-short-enums -Werror=implicit-function-declaration -D_REENTRANT -DFFI_STATIC_BUILD \
    -DNO_JAWT -DNO_WEAK_GLOBALS -DFFI_MMAP_EXEC_WRIT=1 -DFFI_MMAP_EXEC_SELINUX=0 \
    '-Dmalloc_getpagesize=getpagesize()' "-DJNA_JNI_VERSION=\"$2\"" "-DCHECKSUM=\"$1\"" \
    -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" -I"$work/jna-headers" \
    -I"$work/ffi/include" -I"$src/native" -o "$out/libjnidispatch.so" \
    "$src/native/dispatch.c" "$src/native/callback.c" "$work/ffi/lib/libffi.a" -ldl
  notices libjnidispatch.so "$src/LICENSE" "$src/AL2.0" "$work/libffi/LICENSE"
  functions libjnidispatch.so Java_com_sun_jna_ "$3"
}

# ------------------------------------------------------------------------------- checks

# Every function Java calls, as many as the mod's own file has, and nothing of glibc.
functions() { # <library> <Java's prefix> <count>
  local found needed
  found=$("$bin/llvm-nm" -D --defined-only "$out/$1" | grep -c " T $2")
  [ "$found" = "$3" ] || { echo "build.sh: $1 has $found functions, not $3" >&2; exit 1; }
  needed=$("$bin/llvm-readelf" -d "$out/$1" | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p' | LC_ALL=C sort | xargs)
  case "$needed" in
    "libc.so libdl.so" | "libc.so libdl.so libm.so" | "libc.so libm.so" | "libc.so") ;;
    "libc.so libdl.so liblog.so libm.so") ;;
    *) echo "build.sh: $1 needs $needed" >&2; exit 1 ;;
  esac
}

# shellcheck source=/dev/null
. "$here/$batch.sh"

(cd "$out" && sha256sum lib*.so > SHA256SUMS && cat SHA256SUMS && wc -c lib*.so)
