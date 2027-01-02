#!/usr/bin/env bash
# Builds the game engine's native side for the Android launcher (stage 3b),
# every part from its own source at a pinned version, for 64-bit ARM
# with the pinned NDK at API 26 (the app's minSdk):
#   - LWJGL (the PojavLauncher lineage's fork, AngelAuraMC/lwjgl3): its jars and its
#     JNI libraries, with libffi linked in;
#   - FreeType, which LWJGL's FreeType binding loads;
#   - OpenAL Soft, the game's sound;
#   - MobileGlues, which gives the game desktop OpenGL on top of the phone's OpenGL ES;
#   - shaderc and SPIRV-Cross, the shader compilers of Minecraft 26.x's renderer;
#   - gl4es, the older OpenGL with its fixed pipeline for the versions before 1.17;
#   - JNA's native library (libjnidispatch.so), which Minecraft 26.4 loads at start.
#   android/engine/build.sh <work folder> <out folder>
# Needs: the pinned NDK in NDK_HOME (build/android-sdk.sh), JDK 25 in JAVA_HOME, git,
# cmake, ninja, make, curl, xz. Every download is checked against the SHA-256 or commit
# below before it is used; LWJGL's build runs offline, so it fetches nothing itself.
set -euo pipefail

work="${1:?work folder}"
out="${2:?out folder}"
here=$(cd "$(dirname "$0")" && pwd)
: "${NDK_HOME:?the NDK (build/android-sdk.sh)}"
: "${JAVA_HOME:?JDK 25}"

# The pins. Licences: LWJGL BSD-3-Clause, libffi MIT, FreeType FTL, OpenAL Soft
# LGPL-2.0-or-later, MobileGlues LGPL-2.1-only, glslang BSD-3-Clause and others (its
# LICENSE.txt), SPIRV-Cross Apache-2.0, xxhash (stbrumme) zlib, flat_hash_map BSL-1.0,
# Apache Ant Apache-2.0 (build tool only), shaderc Apache-2.0, SPIRV-Tools Apache-2.0,
# SPIRV-Headers MIT-style (its LICENSE), gl4es MIT, JNA Apache-2.0 or LGPL-2.1 (we take
# Apache-2.0).
# LWJGL 3.4.3 with the fork's changes, which it keeps on 3.4.1 (branch wip/rebase_3.4.1):
# its diff from upstream 3.4.1, laid over upstream 3.4.3 with a three-way apply, without
# its build.xml and miniz.c, which take android/engine/lwjgl-build.diff and 3.4.3's own
# (the fork's miniz change is for Android before API 24). The same patch puts back the
# #endif of the fork's Android guard in liburing's compat.h, which the three-way apply
# drops next to the #endif 3.4.3 added there. The fork's GLFWVulkan.java stays out too: it
# makes a Vulkan surface itself from a window that would have to be Android's own, while
# upstream's asks GLFW, which here is our stand-in (android/game/glfw).
# android/engine/lwjgl-older-mods.diff gives the core back what LWJGL's modules of 3.3 and
# older call in it (Pointer's UNSAFE and wrap), since mods bring such modules, and the few
# names that mods themselves still use: MemoryUtil's UNSAFE and nglDeleteSync (Modern UI
# 3.10 to 3.12) and memFree of a PointerBuffer (Physics Mod for 1.18.2). It also gives back
# LWJGL 2's names that the fork lacks and mods for 1.7.10 to 1.12.2 call (RenderLib, Hammer
# Core, Sound Physics), only where gl4es has the OpenGL function behind them. The result is
# checked against the tree of a merge of 3.4.3 into the fork's branch, made and read by
# hand.
LWJGL_UPSTREAM=https://github.com/LWJGL/lwjgl3
LWJGL_UPSTREAM_COMMIT=30fac9b95f99cda97312232be25ba55297bf9951 # tag 3.4.3
LWJGL_UPSTREAM_BASE=b800ccffab14396fc529ddb6c931b7c5c5226763 # tag 3.4.1
LWJGL_REPO=https://github.com/AngelAuraMC/lwjgl3
LWJGL_COMMIT=702c2102a2876cdf67d1d57f6819fa2d458217d9 # branch wip/rebase_3.4.1
LWJGL_TREE=2c625771752aa19b08f53eb79ecc317f4533b76f
LWJGL_VERSION=3.4.3
LIBFFI_URL=https://github.com/libffi/libffi/releases/download/v3.8.0/libffi-3.8.0.tar.gz
LIBFFI_SHA256=7da3e2d9a171eb0a038f592ecad3ff2bb2550f3496d87b3b29ad0cf4430c0db4
# Savannah, then SourceForge's copy of the same release (Savannah answered 502 for an
# hour on 2026-12-11).
FREETYPE_URL="https://download.savannah.gnu.org/releases/freetype/freetype-2.14.1.tar.xz https://downloads.sourceforge.net/project/freetype/freetype2/2.14.1/freetype-2.14.1.tar.xz"
FREETYPE_SHA256=32427e8c471ac095853212a37aef816c60b42052d4d9e48230bab3bdf2936ccc
JSPECIFY_URL=https://repo.maven.apache.org/maven2/org/jspecify/jspecify/1.0.0/jspecify-1.0.0.jar
JSPECIFY_SHA256=1fad6e6be7557781e4d33729d49ae1cdc8fdda6fe477bb0cc68ce351eafdfbab
ANT_URL=https://archive.apache.org/dist/ant/binaries/apache-ant-1.10.15-bin.tar.gz
ANT_SHA256=71334d7e5d98cfe53d6c429a648a5021137a967378667306c5f613dff5180506
OPENAL_REPO=https://github.com/kcat/openal-soft
# 1.24.3, not 1.25: 1.25 is built of C++ modules, which failed with the NDK r28 clang.
OPENAL_TAG=1.24.3
OPENAL_COMMIT=dc7d7054a5b4f3bec1dc23a42fd616a0847af948
# gl4es: OpenGL 2.1 with the fixed pipeline on OpenGL ES 2, for the versions before 1.17,
# which MobileGlues does not draw (it gives OpenGL 3.2 and newer).
GL4ES_REPO=https://github.com/ptitSeb/gl4es
GL4ES_COMMIT=bc4314d8369f169d3fa81c5ed1b46b3dba4e74a5 # master, 2026-10-30
# JNA's native side for the game's JNA jar: Mojang's jar carries it for desktop systems
# only, and its linux-aarch64 library needs glibc. 26.4 calls Native.getLastError() before
# anything else and stops with "Loading JNA" when the library does not load. The tag of
# the game's jar (5.19.1), its native API 7.0.4; JNA takes any 7.x native at least as new.
JNA_REPO=https://github.com/java-native-access/jna
JNA_TAG=5.19.1
JNA_COMMIT=1a91122853f6ab6f1fb2a4a284a6cf2ed8af0a4d # the commit tag 5.19.1 points to
JNA_NATIVE=7.0.4
MG_REPO=https://github.com/MobileGL-Dev/MobileGlues
MG_COMMIT=97558a69157b033b890958b1e49258c5b51a80c6
# MobileGlues' submodules, at the commits its tree pins (perfetto is left out: it is
# only for profiling, which is off).
MG_SUBMODULES=(
  "MobileGlues-cpp/3rdparty/glslang https://github.com/KhronosGroup/glslang f5f664dee8146676b04a332a7233959fc3ce9681"
  "MobileGlues-cpp/3rdparty/SPIRV-Cross https://github.com/KhronosGroup/SPIRV-Cross a0fba56c34a6700f1724bf9b751da5b488a3775c"
  "MobileGlues-cpp/3rdparty/xxhash https://github.com/stbrumme/xxhash c2866db364b6ea3a11933e62235ddc166ba18565"
  "MobileGlues-cpp/include/ska https://github.com/MobileGL-Dev/flat_hash_map 21c1cec95abee1beef827e4a7c95f692875d9594"
)
# shaderc for Minecraft 26.x: its renderer (RenderPearl) compiles the game's GLSL to SPIR-V
# with LWJGL's shaderc binding before anything is drawn, also on OpenGL. v2026.4, with
# glslang, SPIRV-Tools and SPIRV-Headers at the commits its DEPS file pins (abseil, re2,
# effcee and googletest are only for its tests, which are not built).
SHADERC_REPO=https://github.com/google/shaderc
SHADERC_TAG=v2026.4
SHADERC_COMMIT=b64fd42c4a2a9d501c47aca5d3571f7673a5e9cc # the commit tag v2026.4 points to
SHADERC_DEPS=(
  "glslang https://github.com/KhronosGroup/glslang e1b562a8bed273a02f30b59b66a5d499793cede5"
  "spirv-tools https://github.com/KhronosGroup/SPIRV-Tools ef96ed763b43b59b33b31b362f09a02b729fa1c9"
  "spirv-headers https://github.com/KhronosGroup/SPIRV-Headers 04fd3caa1e8267e4d95c806cad901181728e1006"
)

api=26
target=aarch64-linux-android
abi=arm64-v8a
toolchain="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
[ -x "$toolchain/bin/${target}${api}-clang" ] || {
  echo "::error::no NDK clang for $target$api" >&2
  exit 2
}
mkdir -p "$work" "$out"
work=$(cd "$work" && pwd)
out=$(cd "$out" && pwd)
jobs=$(nproc)
git() { command git -c core.hooksPath=/dev/null -c advice.detachedHead=false "$@"; }

# A download, checked before anything reads it. The URL may be several, separated by
# spaces: each is tried in turn (the sum, not the host, says the file is right).
fetch() { # <url[ url...]> <sha256> <file>
  local url
  for url in $1; do
    curl -sSfL --retry 4 -o "$3.part" "$url" && break
    rm -f "$3.part"
  done
  [ -f "$3.part" ] || { echo "::error::$(basename "$3") could not be downloaded" >&2; exit 1; }
  echo "$2  $3.part" | sha256sum -c --quiet || {
    echo "::error::$(basename "$3") does not match its pinned SHA-256" >&2
    exit 1
  }
  mv "$3.part" "$3"
}
# A git tree at one commit, fetched by that commit and checked.
checkout() { # <url> <commit> <folder>
  rm -rf "$3"
  git init --quiet "$3"
  # No maintenance in the background after a fetch: it rewrites .git/shallow while the
  # next fetch into the same folder reads it ("shallow file has changed since we read
  # it", the public Build of 1.0.0).
  git -C "$3" config gc.auto 0
  git -C "$3" config maintenance.auto false
  git -C "$3" fetch --quiet --no-auto-maintenance --depth 1 "$1" "$2"
  git -C "$3" checkout --quiet --force FETCH_HEAD
  [ "$(git -C "$3" rev-parse HEAD)" = "$2" ] || {
    echo "::error::$1 is not at the pinned commit" >&2
    exit 1
  }
}
cmake_android() { # <source> <build> [options...]; CMAKE_TARGET builds one target only
  local src="$1" build="$2"
  shift 2
  # The build machine's pkg-config would hand the cross build its own headers.
  PKG_CONFIG_LIBDIR=/nonexistent PKG_CONFIG_PATH= cmake -S "$src" -B "$build" -G Ninja \
    -DCMAKE_TOOLCHAIN_FILE="$NDK_HOME/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI="$abi" -DANDROID_PLATFORM="android-$api" -DANDROID_STL=c++_static \
    -DCMAKE_BUILD_TYPE=Release "$@" > "$build.configure.log" 2>&1 || {
    tail -60 "$build.configure.log"
    exit 1
  }
  cmake --build "$build" -j "$jobs" ${CMAKE_TARGET:+--target "$CMAKE_TARGET"} \
    > "$build.build.log" 2>&1 || {
    grep -E 'error|Error' "$build.build.log" | head -40
    tail -40 "$build.build.log"
    exit 1
  }
}

lib="$work/lib"
rm -rf "$lib"
mkdir -p "$lib" "$work/downloads"
dl="$work/downloads"

# 1. OpenAL Soft with Android's OpenSL ES; no utilities, examples, tests or RTKit. The
# NDK declares C11 threads only from API 30, so OpenAL Soft takes its pthread side.
echo "OpenAL Soft $OPENAL_TAG"
checkout "$OPENAL_REPO" "$OPENAL_COMMIT" "$work/openal-soft"
cmake_android "$work/openal-soft" "$work/openal-build" \
  -DALSOFT_UTILS=OFF -DALSOFT_EXAMPLES=OFF -DALSOFT_TESTS=OFF -DALSOFT_INSTALL=OFF \
  -DALSOFT_NO_CONFIG_UTIL=ON -DALSOFT_RTKIT=OFF -DALSOFT_BACKEND_OBOE=OFF \
  -DCMAKE_C_FLAGS=-D__STDC_NO_THREADS__ -DCMAKE_CXX_FLAGS=-D__STDC_NO_THREADS__
cp "$work/openal-build/libopenal.so" "$lib/"

# 2. MobileGlues with its submodules.
echo "MobileGlues ${MG_COMMIT:0:12}"
checkout "$MG_REPO" "$MG_COMMIT" "$work/mobileglues"
for entry in "${MG_SUBMODULES[@]}"; do
  read -r path url commit <<< "$entry"
  [ "$(git -C "$work/mobileglues" ls-tree HEAD "$path" | awk '{print $3}')" = "$commit" ] || {
    echo "::error::MobileGlues no longer pins $path at ${commit:0:12}" >&2
    exit 1
  }
  checkout "$url" "$commit" "$work/mobileglues/$path"
done
# Our changes to MobileGlues (mobileglues.diff, every hunk must apply), the first two for the
# game's shaders from 26.x on: its pass that strips
# uniform initialisers takes "uniform" as a keyword only, not inside the game's names
# (_uniform_instance_00_01); its dev line fixes that in another way (7bb2325). And a
# fragment output array becomes one output per element, since OpenGL ES (and Mali's
# compiler) lets an output array be indexed by a constant only. And 8-bit texture
# updates through a buffer with rows of 64 pixels where the launcher sets
# LAUNCHER_UPLOADS=pitch (Adreno 5xx); off unless that variable is set.
# With LAUNCHER_UPLOADS=batch (PowerVR behind ANGLE) the many small updates of
# animated sprites go to the driver as a few large ones (gl/upload_batch.cpp).
# With LAUNCHER_GL_THREAD=on the driver works on a thread of its own (gl/command_thread.cpp),
# with =times it says which of its functions the time goes to; a phone lab try for now.
# And a shader the driver has refused is tried once more with its matrices spelled out,
# for old PowerVR compilers.
# For mods' own graphics (Cosmic Horizons stopped at the title screen): a shader's macros
# over several lines and its own declaration of gl_FragDepth are taken in every #version,
# as desktop drivers take them, and an empty three-channel texture (GL_RGB16, GL_RGB16F,
# GL_RGB32F) that is drawn into gets a fourth channel where the driver needs one.
git -c core.hooksPath=/dev/null -C "$work/mobileglues" apply --whitespace=nowarn "$here/mobileglues.diff"
# Its default folder is shared storage (/sdcard/MG), where another app could leave a
# config.json or a shader cache for it to read. Ours has no default: without MG_DIR_PATH
# it gets a path that can never be created, and the launcher always sets MG_DIR_PATH to a
# folder of the app's own.
sed -i 's#"/sdcard/MG"#"/dev/null/MG"#; s#"/sdcard/MG/buf/"#"/dev/null/MG/buf/"#' \
  "$work/mobileglues/MobileGlues-cpp/config/config.cpp" \
  "$work/mobileglues/MobileGlues-cpp/gl/buffer.cpp"
if grep -rqF --include='*.cpp' --include='*.h' --include='*.c' '"/sdcard' \
  "$work/mobileglues/MobileGlues-cpp/config" "$work/mobileglues/MobileGlues-cpp/gl" \
  "$work/mobileglues/MobileGlues-cpp/egl" "$work/mobileglues/MobileGlues-cpp/gles"; then
  echo "::error::MobileGlues still names shared storage" >&2
  exit 1
fi
cmake_android "$work/mobileglues/MobileGlues-cpp" "$work/mobileglues-build"
cp "$work/mobileglues-build/libmobileglues.so" "$lib/"

# 2b. shaderc as LWJGL's libshaderc.so: its static library with glslang and SPIRV-Tools in
# it, linked into one shared library that shows the shaderc_ C functions and SPIRV-Tools'
# spv ones only (LWJGL's SPV class reads them from this library: 26.4's renderer checks
# every shader with spvValidate, also on OpenGL, and dies at spvSoftwareVersionString
# without them). No HLSL
# (RenderPearl's shaders are GLSL), no tools, tests or examples. Its install rules stay
# on (nothing is installed: one target is built): with them off for SPIRV-Tools only,
# glslang's export set names SPIRV-Tools-opt and CMake refuses to configure. shaderc
# builds with hidden symbols and marks its API visible only for its shared library, so the
# static one is compiled as that (SHADERC_SHAREDLIB, SHADERC_IMPLEMENTATION).
echo "shaderc $SHADERC_TAG"
checkout "$SHADERC_REPO" "$SHADERC_COMMIT" "$work/shaderc"
for entry in "${SHADERC_DEPS[@]}"; do
  read -r name url commit <<< "$entry"
  grep -qE "'${name//-/_}_revision': *'$commit'" "$work/shaderc/DEPS" || {
    echo "::error::shaderc $SHADERC_TAG no longer pins $name at ${commit:0:12}" >&2
    exit 1
  }
  checkout "$url" "$commit" "$work/shaderc/third_party/$name"
done
CMAKE_TARGET=shaderc_combined cmake_android "$work/shaderc" "$work/shaderc-build" \
  -DSHADERC_SKIP_TESTS=ON -DSHADERC_SKIP_EXAMPLES=ON -DSHADERC_SKIP_EXECUTABLES=ON \
  -DSHADERC_SKIP_COPYRIGHT_CHECK=ON -DSHADERC_ENABLE_HLSL=OFF \
  -DSHADERC_ENABLE_WERROR_COMPILE=OFF -DSPIRV_SKIP_EXECUTABLES=ON -DSPIRV_SKIP_TESTS=ON \
  -DSPIRV_WERROR=OFF -DENABLE_GLSLANG_BINARIES=OFF -DGLSLANG_TESTS=OFF \
  -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
  "-DCMAKE_CXX_FLAGS=-DSHADERC_SHAREDLIB -DSHADERC_IMPLEMENTATION"
printf '{\n  global: shaderc_*; spv*;\n  local: *;\n};\n' > "$work/shaderc.map"
"$toolchain/bin/${target}${api}-clang++" -shared -fPIC -o "$lib/libshaderc.so" \
  -Wl,--whole-archive "$work/shaderc-build/libshaderc/libshaderc_combined.a" \
  -Wl,--no-whole-archive -static-libstdc++ -Wl,-soname,libshaderc.so \
  -Wl,--version-script="$work/shaderc.map" -Wl,-z,relro,-z,now -Wl,--no-undefined \
  -Wl,--build-id=none -lm
# The list is read once: a grep -q at the end of a pipe stops reading at its match, and
# with pipefail the writer's broken pipe failed checks like this now and then (every
# check here reads all it is given for that reason).
shown=$("$toolchain/bin/llvm-nm" -D --defined-only "$lib/libshaderc.so")
for symbol in shaderc_compile_into_spv spvSoftwareVersionString spvContextCreate spvValidate; do
  grep -qx "[0-9a-f]* T $symbol" <<< "$shown" || {
    echo "::error::libshaderc.so does not show $symbol" >&2
    head -20 <<< "$shown" >&2
    exit 1
  }
done

# 2c. SPIRV-Cross as LWJGL's libspirv-cross.so (its spvc binding): Minecraft 26.x's
# renderer turns the SPIR-V shaderc made into the GLSL the driver takes. The same tree
# and commit MobileGlues pins and builds in (step 2), here its C API with every backend
# in one shared library that shows the spvc_ functions only; no tool, no tests.
echo "SPIRV-Cross"
spvc_src="$work/mobileglues/MobileGlues-cpp/3rdparty/SPIRV-Cross"
test -f "$spvc_src/spirv_cross_c.h" || {
  echo "::error::MobileGlues no longer carries SPIRV-Cross where it did" >&2
  exit 1
}
cmake_android "$spvc_src" "$work/spvc-build" -DSPIRV_CROSS_STATIC=ON \
  -DSPIRV_CROSS_SHARED=OFF -DSPIRV_CROSS_CLI=OFF -DSPIRV_CROSS_ENABLE_TESTS=OFF \
  -DSPIRV_CROSS_SKIP_INSTALL=ON -DCMAKE_POSITION_INDEPENDENT_CODE=ON
printf '{\n  global: spvc_*;\n  local: *;\n};\n' > "$work/spvc.map"
"$toolchain/bin/${target}${api}-clang++" -shared -fPIC -o "$lib/libspirv-cross.so" \
  -Wl,--whole-archive "$work/spvc-build"/libspirv-cross-*.a -Wl,--no-whole-archive \
  -static-libstdc++ -Wl,-soname,libspirv-cross.so -Wl,--version-script="$work/spvc.map" \
  -Wl,-z,relro,-z,now -Wl,--no-undefined -Wl,--build-id=none -lm
"$toolchain/bin/llvm-nm" -D --defined-only "$lib/libspirv-cross.so" | grep ' T spvc_context_create$' >/dev/null || {
  echo "::error::libspirv-cross.so does not show spvc_context_create" >&2
  "$toolchain/bin/llvm-nm" -D --defined-only "$lib/libspirv-cross.so" | head -20 >&2
  exit 1
}

# 2d. gl4es as libgl4es.so: OpenGL 2.1 on the phone's OpenGL ES 2 for the versions
# before 1.17. Its context is the system's EGL (the window stand-in makes it); gl4es
# itself opens the system's libGLESv2.so and libEGL.so by their names. Android takes
# lib<name>.so only, and the name must never be the system's libGL.
echo "gl4es ${GL4ES_COMMIT:0:12}"
checkout "$GL4ES_REPO" "$GL4ES_COMMIT" "$work/gl4es"
# Our fixes (gl4es.diff, every hunk must apply), found with a mod that draws chunks by its own
# shaders (Nothirium): a client array set after a buffer's attribute kept that buffer and read
# past it, quads far into a large buffer took 16-bit indices or began at its start, and the
# fog and the other switches ES 2 does not know were asked of the driver. A buffer made with
# a _COPY or _READ usage stayed in the game's memory, and Adreno's driver copied all of it for
# every draw (3 GB of graphics memory, 1 fps). A new buffer that got a deleted one's name was
# drawn from address 0, and so was a buffer filled through GL_COPY_WRITE_BUFFER, which gl4es did
# not know: a mod's mesh buffer that grew ended the game. A copy between buffers without memory is
# an OpenGL error, not a crash, and arrays shared for the next draw are dropped after it. Forge's framebuffer with a stencil, which Create
# for 1.16.5 asks for at the start, was never complete (GL_DEPTH32F_STENCIL8).
git -c core.hooksPath=/dev/null -C "$work/gl4es" apply --whitespace=nowarn "$here/gl4es.diff"
sed -i 's/set_target_properties(GL PROPERTIES SUFFIX ".so.1")/set_target_properties(GL PROPERTIES OUTPUT_NAME gl4es)/' \
  "$work/gl4es/src/CMakeLists.txt"
grep -q 'OUTPUT_NAME gl4es)' "$work/gl4es/src/CMakeLists.txt" || {
  echo "::error::gl4es names its library elsewhere now" >&2
  exit 1
}
# Its CMake leaves the GLX part (glXGetProcAddress and the buffer swap) out of anything
# but Linux; its own Android.mk builds these five files, so we do the same.
perl -0pi -e 's{(else\(\)\n    include_directories\(glx\)\n    list\(APPEND GL_SRC\n        \$\{CMAKE_CURRENT_SOURCE_DIR\}/glx/hardext\.c\n)}{$1        \$\{CMAKE_CURRENT_SOURCE_DIR\}/glx/glx.c\n        \$\{CMAKE_CURRENT_SOURCE_DIR\}/glx/lookup.c\n        \$\{CMAKE_CURRENT_SOURCE_DIR\}/glx/gbm.c\n        \$\{CMAKE_CURRENT_SOURCE_DIR\}/glx/streaming.c\n}' \
  "$work/gl4es/src/CMakeLists.txt"
[ "$(grep -c 'glx/lookup.c' "$work/gl4es/src/CMakeLists.txt")" = 2 ] || {
  echo "::error::gl4es lists its GLX files elsewhere now" >&2
  exit 1
}
CMAKE_TARGET=GL cmake_android "$work/gl4es" "$work/gl4es-build" -DNOX11=ON
so=$(find "$work/gl4es-build" "$work/gl4es/lib" -name libgl4es.so -type f 2>/dev/null | head -1)
[ -n "$so" ] || { echo "::error::gl4es left no libgl4es.so" >&2; exit 1; }
cp "$so" "$lib/"
# What LWJGL looks the OpenGL functions up with.
"$toolchain/bin/llvm-nm" -D --defined-only "$lib/libgl4es.so" | grep ' T glXGetProcAddress$' >/dev/null || {
  echo "::error::libgl4es.so does not show glXGetProcAddress" >&2
  exit 1
}

# 3. FreeType for LWJGL's binding: shared, without zlib, brotli, bzip2, png or harfbuzz.
echo "FreeType"
fetch "$FREETYPE_URL" "$FREETYPE_SHA256" "$dl/freetype.tar.xz"
rm -rf "$work/freetype"
mkdir -p "$work/freetype"
tar -xf "$dl/freetype.tar.xz" -C "$work/freetype" --strip-components 1
(
  cd "$work/freetype"
  CC="$toolchain/bin/${target}${api}-clang" AR="$toolchain/bin/llvm-ar" \
    RANLIB="$toolchain/bin/llvm-ranlib" ./configure --host="$target" \
    --prefix="$work/freetype/prefix" --without-zlib --with-brotli=no --with-bzip2=no \
    --with-png=no --with-harfbuzz=no --enable-static=no --enable-shared=yes \
    > "$work/freetype.configure.log" 2>&1 || { tail -40 "$work/freetype.configure.log"; exit 1; }
  make -j "$jobs" > "$work/freetype.build.log" 2>&1 || { tail -40 "$work/freetype.build.log"; exit 1; }
  make install > /dev/null
)
cp "$work/freetype/prefix/lib/libfreetype.so" "$lib/"

# 4. libffi, linked into LWJGL's core library.
echo "libffi"
fetch "$LIBFFI_URL" "$LIBFFI_SHA256" "$dl/libffi.tar.gz"
rm -rf "$work/libffi"
mkdir -p "$work/libffi"
tar -xf "$dl/libffi.tar.gz" -C "$work/libffi" --strip-components 1
(
  cd "$work/libffi"
  ./configure --host="$target" --prefix="$work/libffi/prefix" --disable-shared \
    --enable-static --disable-multi-os-directory --disable-docs \
    CC="$toolchain/bin/${target}${api}-clang" CXX="$toolchain/bin/${target}${api}-clang++" \
    AR="$toolchain/bin/llvm-ar" RANLIB="$toolchain/bin/llvm-ranlib" CFLAGS="-O2 -fPIC" \
    > "$work/libffi.configure.log" 2>&1 || { tail -40 "$work/libffi.configure.log"; exit 1; }
  make -j "$jobs" > "$work/libffi.build.log" 2>&1 || { tail -40 "$work/libffi.build.log"; exit 1; }
  make install > /dev/null
)

# 4b. JNA's libjnidispatch.so, from its own tree: its JNI headers from its Java sources
# (javac -h), its C with the defines of its own Android build (native/Makefile) and the
# libffi above linked in. The game process finds it by jna.boot.library.path, the app's
# library folder (GameActivity), before JNA looks into the jar.
echo "JNA $JNA_TAG"
checkout "$JNA_REPO" "$JNA_COMMIT" "$work/jna"
grep -q "<property name=\"jni.revision\" value=\"${JNA_NATIVE##*.}\"/>" "$work/jna/common.xml" || {
  echo "::error::JNA $JNA_TAG no longer has native API $JNA_NATIVE" >&2
  exit 1
}
rm -rf "$work/jna-headers" "$work/jna-classes"
mkdir -p "$work/jna-headers" "$work/jna-classes"
"$JAVA_HOME/bin/javac" -nowarn -proc:none -sourcepath "$work/jna/src" -h "$work/jna-headers" \
  -d "$work/jna-classes" "$work/jna/src/com/sun/jna/Native.java" \
  "$work/jna/src/com/sun/jna/Function.java" "$work/jna/src/com/sun/jna/win32/DLLCallback.java" \
  > "$work/jna.javac.log" 2>&1 || { tail -40 "$work/jna.javac.log"; exit 1; }
"$toolchain/bin/${target}${api}-clang" -shared -fPIC -O2 -fno-omit-frame-pointer \
  -fno-strict-aliasing -ffunction-sections -funwind-tables -fno-short-enums \
  -Werror=implicit-function-declaration -D_REENTRANT -DFFI_STATIC_BUILD -DNO_JAWT \
  -DNO_WEAK_GLOBALS -DFFI_MMAP_EXEC_WRIT=1 -DFFI_MMAP_EXEC_SELINUX=0 \
  '-Dmalloc_getpagesize=getpagesize()' "-DJNA_JNI_VERSION=\"$JNA_NATIVE\"" \
  "-DCHECKSUM=\"$JNA_COMMIT\"" -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" \
  -I"$work/jna-headers" -I"$work/libffi/prefix/include" -I"$work/jna/native" \
  "$work/jna/native/dispatch.c" "$work/jna/native/callback.c" "$work/libffi/prefix/lib/libffi.a" \
  -Wl,-z,max-page-size=16384 -Wl,--no-undefined -ldl -o "$lib/libjnidispatch.so" \
  > "$work/jna.build.log" 2>&1 || { grep -E 'error' "$work/jna.build.log" | head -40; exit 1; }
# Every native method of JNA's Native and Function is in it.
"$toolchain/bin/llvm-nm" -D --defined-only --format=just-symbols "$lib/libjnidispatch.so" |
  grep '^Java_com_sun_jna_Native_getLastError$' >/dev/null || {
  echo "::error::libjnidispatch.so has no Native.getLastError" >&2
  exit 1
}

# 5. LWJGL with Apache Ant, offline. The fork keeps its generated sources in the tree, so
# its generator (Kotlin) is skipped, as in the fork's own Android build. JSpecify is the
# one library the Java build needs.
echo "LWJGL $LWJGL_VERSION (${LWJGL_UPSTREAM_COMMIT:0:12} with fork ${LWJGL_COMMIT:0:12})"
fetch "$ANT_URL" "$ANT_SHA256" "$dl/ant.tar.gz"
rm -rf "$work/ant"
mkdir -p "$work/ant"
tar -xf "$dl/ant.tar.gz" -C "$work/ant" --strip-components 1
fetch "$JSPECIFY_URL" "$JSPECIFY_SHA256" "$dl/jspecify.jar"
src="$work/lwjgl3"
checkout "$LWJGL_UPSTREAM" "$LWJGL_UPSTREAM_COMMIT" "$src"
git -C "$src" fetch --quiet --no-auto-maintenance --depth 1 "$LWJGL_UPSTREAM" "$LWJGL_UPSTREAM_BASE"
git -C "$src" fetch --quiet --no-auto-maintenance --depth 1 "$LWJGL_REPO" "$LWJGL_COMMIT"
git -C "$src" diff --binary "$LWJGL_UPSTREAM_BASE" "$LWJGL_COMMIT" -- . ':(exclude)build.xml' \
  ':(exclude)modules/lwjgl/core/src/main/c/dependencies/miniz/miniz.c' \
  ':(exclude)modules/lwjgl/glfw/src/generated/java/org/lwjgl/glfw/GLFWVulkan.java' |
  git -C "$src" apply --3way --index --whitespace=nowarn > "$work/lwjgl.apply.log" 2>&1 || {
  grep -v '^Applied patch' "$work/lwjgl.apply.log" | tail -40
  exit 1
}
git -C "$src" apply --index "$here/lwjgl-build.diff"
git -C "$src" apply --index "$here/lwjgl-older-mods.diff"
[ "$(git -C "$src" write-tree)" = "$LWJGL_TREE" ] || {
  echo "::error::LWJGL 3.4.3 with the fork's changes is not the checked tree" >&2
  exit 1
}
# LWJGL opens the game's libraries (our GLFW and SDL stand-ins, OpenAL, the OpenGL
# library) with a dlopen that the compiler turns into a jump: Android's linker then finds
# the Java runtime's own code as the caller, which is no library. Before Android 11 it
# loads for such a caller into a namespace apart from the app's, so the stand-in got a
# second copy of the game host (libgamehost.so) that the game screen never gives a window
# or input: the game started and drew nothing (a Galaxy S8 on Android 9). A real call
# keeps the caller in LWJGL's library, which is in the app's namespace.
dlopen_c="$src/modules/lwjgl/core/src/generated/c/linux/org_lwjgl_system_linux_DynamicLinkLoader.c"
sed -i 's/^JNIEXPORT jlong JNICALL Java_org_lwjgl_system_linux_DynamicLinkLoader_ndlopen(/__attribute__((disable_tail_calls)) &/' \
  "$dlopen_c"
grep -q '^__attribute__((disable_tail_calls)) JNIEXPORT jlong JNICALL Java_org_lwjgl_system_linux_DynamicLinkLoader_ndlopen(' "$dlopen_c" || {
  echo "::error::LWJGL's dlopen has moved" >&2
  exit 1
}
# LWJGL 3.4 dropped the structs' mallocStack and callocStack, which the games built on
# LWJGL 3.1 to 3.3 (Minecraft 1.13 to 1.18) call. They come back in the fork's generated
# sources (its generator does not run here: the bin/ touch files below), each the same as
# malloc or calloc on the given or the thread's stack.
# LWJGL 3.4.3 kept one of them itself (Windows' PIXELFORMATDESCRIPTOR): it goes first, so
# that struct gets the same four as every other and none twice.
grep -rlZ --include='*.java' ' callocStack(MemoryStack stack) {' "$src"/modules/lwjgl/*/src/generated/java |
  xargs -0 -r perl -0pi -e '
    s{\n    \@Deprecated\n    public static \w+ callocStack\(MemoryStack stack\) \{\n        return calloc\(stack\);\n    \}\n}{\n};'
if grep -rlq --include='*.java' 'Stack(MemoryStack stack) {' "$src"/modules/lwjgl/*/src/generated/java; then
  echo "::error::LWJGL's own mallocStack or callocStack is not the expected text" >&2
  exit 1
fi
grep -rlZ --include='*.java' 'calloc(MemoryStack stack) {' "$src"/modules/lwjgl/*/src/generated/java |
  xargs -0 perl -0pi -e '
    s{(\n    public static (\w+) calloc\(MemoryStack stack\) \{\n        return new \2\(stack\.ncalloc\(ALIGNOF, 1, SIZEOF\), null\);\n    \}\n)}{$1
    \@Deprecated public static $2 mallocStack() { return malloc(stackGet()); }
    \@Deprecated public static $2 callocStack() { return calloc(stackGet()); }
    \@Deprecated public static $2 mallocStack(MemoryStack stack) { return malloc(stack); }
    \@Deprecated public static $2 callocStack(MemoryStack stack) { return calloc(stack); }
};
    s{(\n    public static (\w+)\.Buffer calloc\(int capacity, MemoryStack stack\) \{\n        return new Buffer\(stack\.ncalloc\(ALIGNOF, capacity, SIZEOF\), capacity\);\n    \}\n)}{$1
    \@Deprecated public static $2.Buffer mallocStack(int capacity) { return malloc(capacity, stackGet()); }
    \@Deprecated public static $2.Buffer callocStack(int capacity) { return calloc(capacity, stackGet()); }
    \@Deprecated public static $2.Buffer mallocStack(int capacity, MemoryStack stack) { return malloc(capacity, stack); }
    \@Deprecated public static $2.Buffer callocStack(int capacity, MemoryStack stack) { return calloc(capacity, stack); }
};'
# Every struct and struct buffer got them: a change in the fork's text stops the build.
count() { grep -rl --include='*.java' "$1" "$src"/modules/lwjgl/*/src/generated/java | wc -l; }
structs=$(count 'calloc(MemoryStack stack) {')
buffers=$(count 'calloc(int capacity, MemoryStack stack) {')
if [ "$structs" -lt 1000 ] || [ "$(count ' callocStack(MemoryStack stack) {')" != "$structs" ] ||
  [ "$(count ' callocStack(int capacity, MemoryStack stack) {')" != "$buffers" ]; then
  echo "::error::LWJGL's structs did not all get mallocStack and callocStack" >&2
  exit 1
fi
echo "LWJGL: mallocStack and callocStack in $structs structs and $buffers buffers"
# LWJGL 3.4's stb resizes with stb_image_resize 2, whose calls differ from version 1's.
# Every game on LWJGL 3.3 or older (Minecraft 1.13 to 1.21) resizes its screenshots and
# world icons with version 1's `nstbir_resize_uint8`, and stopped there with
# NoSuchMethodError; JourneyMap calls `nstbir_resize_uint8_generic` itself. Both come back
# over version 2's resize. Version 1 counted its edges from 1, version 2 from 0; the filters
# have the same numbers. The simple call has 1 to 4 channels and no alpha of their own.
# The game always gives the place for the result; without one it fails, as version 1 would
# have, instead of version 2 making one that nothing frees.
resize="$src/modules/lwjgl/stb/src/generated/java/org/lwjgl/stb/STBImageResize.java"
perl -0pi -e '
  s{(\n    // --- \[ stbir_resize_uint8_linear \] ---\n)}{
    // --- [ stbir_resize_uint8, stb_image_resize 1 ] ---

    \@Deprecated
    public static int nstbir_resize_uint8(long input_pixels, int input_w, int input_h, int input_stride_in_bytes, long output_pixels, int output_w, int output_h, int output_stride_in_bytes, int num_channels) {
        return nstbir_resize_uint8_generic(input_pixels, input_w, input_h, input_stride_in_bytes, output_pixels, output_w, output_h, output_stride_in_bytes, num_channels, -1, 0, 1, 0, 0, NULL);
    }

    \@Deprecated
    public static int nstbir_resize_uint8_generic(long input_pixels, int input_w, int input_h, int input_stride_in_bytes, long output_pixels, int output_w, int output_h, int output_stride_in_bytes, int num_channels, int alpha_channel, int flags, int edge_wrap_mode, int filter, int space, long alloc_context) {
        boolean premultiplied = (flags & 1) != 0;
        int layout;
        switch (num_channels) {
            case 1: layout = STBIR_1CHANNEL; break;
            case 2: layout = alpha_channel == 1 ? premultiplied ? STBIR_RA_PM : STBIR_RA : STBIR_2CHANNEL; break;
            case 3: layout = STBIR_RGB; break;
            case 4: layout = alpha_channel == 3 ? premultiplied ? STBIR_RGBA_PM : STBIR_RGBA : STBIR_4CHANNEL; break;
            default: return 0;
        }
        if (input_pixels == NULL || output_pixels == NULL || edge_wrap_mode < 1 || edge_wrap_mode > 4 || filter < 0 || filter > 5) return 0;
        int type = space != 1 ? STBIR_TYPE_UINT8 : (flags & 2) != 0 ? STBIR_TYPE_UINT8_SRGB_ALPHA : STBIR_TYPE_UINT8_SRGB;
        return nstbir_resize(input_pixels, input_w, input_h, input_stride_in_bytes, output_pixels, output_w, output_h, output_stride_in_bytes, layout, type, edge_wrap_mode - 1, filter) == NULL ? 0 : 1;
    }
$1}' "$resize"
grep -q 'public static int nstbir_resize_uint8(long input_pixels' "$resize" || {
  echo "::error::LWJGL's STBImageResize did not get stb_image_resize 1's nstbir_resize_uint8" >&2
  exit 1
}
# LWJGL 3.4's tinyfd takes the message box's default button as a number and answers one,
# where 3.3 and older took and gave a boolean. The games on those (Minecraft 1.13 to
# 1.21) and their mods call the old shape and stopped with NoSuchMethodError (Memory
# Settings warns about little memory with it, before the title screen). It comes back
# next to the new one.
# A phone has none of the programs tinyfd shows a box with, and without them it asks on
# a console nobody can answer: the box's words go to the game's log instead, and the
# answer is the default button. A box with "OK" and "Cancel" offers to do something, and
# nobody agreed to it, so it is cancelled: Memory Settings has OK as its default, and OK
# opens a hosting company's page and ends the game.
dialogs="$src/modules/lwjgl/tinyfd/src/generated/java/org/lwjgl/util/tinyfd/TinyFileDialogs.java"
perl -0pi -e '
  s{public static native (int ntinyfd_messageBox\(long aTitle, long aMessage, long aDialogType, long aIconType, int aDefaultButton\));\n}{public static $1 \{
        System.err.println("[tinyfd] " + memUTF8Safe(aTitle) + ": " + memUTF8Safe(aMessage));
        return "okcancel".equals(memUTF8Safe(aDialogType)) ? 0 : aDefaultButton;
    \}

    \@Deprecated
    public static boolean tinyfd_messageBox(\@Nullable ByteBuffer aTitle, \@Nullable ByteBuffer aMessage, ByteBuffer aDialogType, ByteBuffer aIconType, boolean aDefaultButton) \{
        return tinyfd_messageBox(aTitle, aMessage, aDialogType, aIconType, aDefaultButton ? 1 : 0) != 0;
    \}

    \@Deprecated
    public static boolean tinyfd_messageBox(\@Nullable CharSequence aTitle, \@Nullable CharSequence aMessage, CharSequence aDialogType, CharSequence aIconType, boolean aDefaultButton) \{
        return tinyfd_messageBox(aTitle, aMessage, aDialogType, aIconType, aDefaultButton ? 1 : 0) != 0;
    \}
}' "$dialogs"
if grep -q 'native int ntinyfd_messageBox(' "$dialogs" ||
  [ "$(grep -c 'public static boolean tinyfd_messageBox(' "$dialogs")" != 2 ]; then
  echo "::error::LWJGL's TinyFileDialogs did not get the message box of LWJGL 3.3" >&2
  exit 1
fi
native="$src/bin/libs/native/linux/arm64/org/lwjgl"
mkdir -p "$native/freetype" "$src/bin/libs/java" "$src/bin/classes/generator" \
  "$src/bin/classes/templates/META-INF"
cp "$work/libffi/prefix/lib/libffi.a" "$native/"
cp "$lib/libfreetype.so" "$native/freetype/"
cp "$dl/jspecify.jar" "$src/bin/libs/java/jspecify.jar"
# LWJGL's release target insists on a JDK 8 (JAVA8_HOME) to compile against, which would
# also put JDK 8's rt.jar on every javac call; we build with JDK 25 alone.
sed -i 's#<fail message="The JAVA8_HOME environment variable is not set." if:set="jdk11">#<fail message="The JAVA8_HOME environment variable is not set." if:set="lwjgl.java8.required">#' \
  "$src/build.xml"
grep -q 'if:set="lwjgl.java8.required"' "$src/build.xml" || {
  echo "::error::LWJGL's JDK 8 check has moved" >&2
  exit 1
}
touch "$src/bin/libs/touch.txt" "$src/bin/libs/native/linux/arm64/touch.txt" \
  "$src/bin/classes/generator/touch.txt" "$src/bin/classes/templates/touch.txt" \
  "$src/bin/classes/generator/generated-touch.txt"
bindings=(
  # What the game and its libraries load, plus EGL for the phone check.
  assimp=false bgfx=false cuda=false egl=true fmod=false harfbuzz=false hwloc=false
  jawt=false jemalloc=true ktx=false libdivide=false llvm=false lmdb=false lz4=false
  meow=false meshoptimizer=false msdfgen=false nfd=false nuklear=false odbc=false
  opengles=false opencl=false openvr=false openxr=false opus=false par=false
  remotery=false renderdoc=false rpmalloc=false sse=false tinyexr=false tootle=false
  xxhash=false yoga=false zstd=false spng=true tinyfd=true shaderc=true sdl=true
  vulkan=true vma=true spvc=true
)
props=()
for binding in "${bindings[@]}"; do props+=("-Dbinding.$binding"); done
(
  cd "$src"
  ANDROID_NDK_HOME="$NDK_HOME" LWJGL_BUILD_ARCH=arm64 LWJGL_BUILD_OFFLINE=true \
    "$work/ant/bin/ant" -Dplatform.linux=true -Dndk.abi="$api" "${props[@]}" \
    -Dbuild.type="release/$LWJGL_VERSION" -Djavadoc.skip=true -Djdk11=true -Djdk17=true \
    -Djdk21=true -Djdk25=true compile compile-native release \
    > "$work/lwjgl.build.log" 2>&1 < /dev/null || {
    grep -nE 'error|BUILD FAILED' "$work/lwjgl.build.log" | head -40
    tail -60 "$work/lwjgl.build.log"
    exit 1
  }
)
find "$native" -name 'liblwjgl*.so' -exec cp {} "$lib/" \;
jars="$work/jars"
rm -rf "$jars"
mkdir -p "$jars"
find "$src/bin/RELEASE" -name '*.jar' ! -name '*-natives-*' ! -name '*-sources.jar' \
  ! -name '*-javadoc.jar' -exec cp {} "$jars/" \;
[ -f "$lib/liblwjgl.so" ] && [ -f "$lib/liblwjgl_opengl.so" ] && [ -f "$jars/lwjgl.jar" ] || {
  echo "::error::LWJGL's build left no core library or jar" >&2
  ls "$lib" "$jars" >&2
  exit 1
}
# LWJGL's dlopen is a call that comes back (bl), never a jump (b): see above.
"$toolchain/bin/llvm-objdump" -d --no-show-raw-insn \
  --disassemble-symbols=Java_org_lwjgl_system_linux_DynamicLinkLoader_ndlopen "$lib/liblwjgl.so" |
  grep -E '^\s*[0-9a-f]+:\s+bl\s.*<dlopen@plt>' >/dev/null || {
  echo "::error::LWJGL's dlopen is not a plain call: the linker would not see LWJGL as the caller" >&2
  exit 1
}
# The structs got their old allocation methods, and GL11 kept LWJGL 2's shapes.
javap -cp "$jars/lwjgl-glfw.jar" org.lwjgl.glfw.GLFWImage |
  grep 'mallocStack(int, org.lwjgl.system.MemoryStack)' >/dev/null || {
  echo "::error::LWJGL's structs have no mallocStack" >&2
  exit 1
}
javap -cp "$jars/lwjgl-stb.jar" org.lwjgl.stb.STBImageResize |
  grep 'public static int nstbir_resize_uint8(long, int, int, int, long, int, int, int, int)' >/dev/null || {
  echo "::error::LWJGL's stb lost stb_image_resize 1's nstbir_resize_uint8" >&2
  exit 1
}
# The names that mods take from LWJGL 3.3 and older (lwjgl-older-mods.diff).
javap -p -cp "$jars/lwjgl.jar" org.lwjgl.system.MemoryUtil |
  grep 'static final sun.misc.Unsafe UNSAFE;' >/dev/null || {
  echo "::error::LWJGL's MemoryUtil has no UNSAFE" >&2
  exit 1
}
javap -cp "$jars/lwjgl-opengl.jar" org.lwjgl.opengl.GL32C |
  grep 'public static void nglDeleteSync(long)' >/dev/null || {
  echo "::error::LWJGL's GL32C has no nglDeleteSync" >&2
  exit 1
}
# The names that mods for 1.7.10 to 1.12.2 take from LWJGL 2 (the same diff).
javap -cp "$jars/lwjgl-opengl.jar" org.lwjgl.opengl.GL20 |
  grep 'public static java.lang.String glGetActiveUniform(int, int, int);' >/dev/null || {
  echo "::error::LWJGL's GL20 has no glGetActiveUniform of LWJGL 2" >&2
  exit 1
}
javap -cp "$jars/lwjgl-opengl.jar" org.lwjgl.opengl.KHRDebug |
  grep 'glDebugMessageCallback(org.lwjgl.opengl.KHRDebugCallback)' >/dev/null || {
  echo "::error::LWJGL's KHRDebug does not take LWJGL 2's callback" >&2
  exit 1
}
javap -cp "$jars/lwjgl-opengl.jar" org.lwjgl.opengl.GL11 |
  grep 'glVertexPointer(int, int, java.nio.DoubleBuffer)' >/dev/null || {
  echo "::error::LWJGL's GL11 takes no client arrays of doubles" >&2
  exit 1
}
javap -cp "$jars/lwjgl-tinyfd.jar" org.lwjgl.util.tinyfd.TinyFileDialogs |
  grep 'public static boolean tinyfd_messageBox(java.lang.CharSequence, java.lang.CharSequence, java.lang.CharSequence, java.lang.CharSequence, boolean)' >/dev/null || {
  echo "::error::LWJGL's tinyfd lost the message box of LWJGL 3.3" >&2
  exit 1
}
javap -cp "$jars/lwjgl-opengl.jar" org.lwjgl.opengl.GL11 | grep 'glGetFloat(int, java.nio.FloatBuffer)' >/dev/null || {
  echo "::error::LWJGL's GL11 lost the fork's LWJGL 2 bridge" >&2
  exit 1
}
# LWJGL's spvc binding looks up every function it names when it loads: each one must be
# in the SPIRV-Cross built in step 2c.
spvc_jar="$jars/lwjgl-spvc.jar"
test -f "$spvc_jar" || { echo "::error::LWJGL's build left no lwjgl-spvc.jar" >&2; exit 1; }
javap -c -p -cp "$spvc_jar" 'org.lwjgl.util.spvc.Spvc$Functions' |
  grep -oE '// String spvc_[A-Za-z0-9_]+$' | awk '{print $3}' | LC_ALL=C sort -u > "$work/spvc-functions.txt"
"$toolchain/bin/llvm-nm" -D --defined-only --format=just-symbols "$lib/libspirv-cross.so" |
  LC_ALL=C sort -u > "$work/spvc-exported.txt"
if [ "$(wc -l < "$work/spvc-functions.txt")" -lt 50 ]; then
  echo "::error::the spvc functions of lwjgl-spvc.jar did not read right" >&2
  exit 1
fi
if LC_ALL=C comm -23 "$work/spvc-functions.txt" "$work/spvc-exported.txt" | grep . >/dev/null; then
  echo "::error::libspirv-cross.so misses functions LWJGL looks up:" >&2
  LC_ALL=C comm -23 "$work/spvc-functions.txt" "$work/spvc-exported.txt" >&2
  exit 1
fi

# 6. Stripped and packed the same way every time.
"$toolchain/bin/llvm-strip" --strip-unneeded "$lib"/*.so
for so in "$lib"/*.so; do
  # Built for arm64 and loadable at API 26 (no text relocations).
  file "$so" | grep 'ARM aarch64' >/dev/null || { echo "::error::$(basename "$so") is not arm64" >&2; exit 1; }
  if "$toolchain/bin/llvm-readelf" -d "$so" | grep TEXTREL >/dev/null; then
    echo "::error::$(basename "$so") has text relocations" >&2
    exit 1
  fi
  # Found by the folder they are loaded from, never through a search path of their own.
  if "$toolchain/bin/llvm-readelf" -d "$so" | grep -E '\((RPATH|RUNPATH)\)' >/dev/null; then
    echo "::error::$(basename "$so") has its own library search path" >&2
    exit 1
  fi
done
# LWJGL's jars carry each library's SHA-1 (META-INF/.../lib*.so.sha1) and warn when the
# library loaded does not match: those sums are of the libraries before stripping, so
# they are written again for the stripped ones, with a fixed time for the same jar.
sums="$work/jar-sums"
for jar in "$jars"/*.jar; do
  rm -rf "$sums"
  mkdir -p "$sums"
  changed=()
  while IFS= read -r entry; do
    so="$lib/$(basename "${entry%.sha1}")"
    [ -f "$so" ] || continue
    mkdir -p "$sums/$(dirname "$entry")"
    sha1sum "$so" | cut -d' ' -f1 | tr -d '\n' > "$sums/$entry"
    touch -d '1980-01-01 00:00:00 UTC' "$sums/$entry"
    changed+=("$entry")
  done < <(unzip -Z1 "$jar" 'META-INF/*.so.sha1' 2>/dev/null || true)
  if [ "${#changed[@]}" -gt 0 ]; then
    (cd "$sums" && TZ=UTC zip -q -X "$jar" "${changed[@]}")
  fi
done
rm -rf "$sums"
pack="$work/engine"
rm -rf "$pack"
mkdir -p "$pack/lib" "$pack/lwjgl"
# Every library's licence goes into the APK beside it (licenses/<name>/), from the same
# trees that were built; versions.txt says where each came from. A tree without a licence
# file stops the build: nothing goes out without its licence.
licence() { # <name> <tree> [more files in the tree...]
  local name="$1" tree="$2" file found=0
  shift 2
  mkdir -p "$pack/licenses/$name"
  for file in "$tree"/* "${@/#/$tree/}"; do
    [ -f "$file" ] || continue
    case "$(basename "$file")" in
      LICENSE* | LICENCE* | COPYING* | NOTICE* | COPYRIGHT* | FTL.TXT | GPLv2.TXT | AL2.0)
        cp "$file" "$pack/licenses/$name/"
        found=1
        ;;
    esac
  done
  [ "$found" = 1 ] || {
    echo "::error::$name has no licence file" >&2
    exit 1
  }
}
licence lwjgl "$src"
# The libraries LWJGL builds into its own (stb, tinyfd, spng, VMA and the like) keep their
# notices beside their sources.
find "$src/modules" -type f \( -iname '*_license*' -o -iname '*-license*' \) \
  -exec cp {} "$pack/licenses/lwjgl/" \;
licence libffi "$work/libffi"
licence freetype "$work/freetype" docs/FTL.TXT docs/GPLv2.TXT docs/LICENSE.TXT
licence openal-soft "$work/openal-soft"
licence mobileglues "$work/mobileglues"
for submodule in "${MG_SUBMODULES[@]}"; do
  read -r path _ _ <<< "$submodule"
  licence "mobileglues-$(basename "$path")" "$work/mobileglues/$path"
done
licence gl4es "$work/gl4es"
licence jna "$work/jna" AL2.0
licence shaderc "$work/shaderc"
for dep in "${SHADERC_DEPS[@]}"; do
  read -r name _ _ <<< "$dep"
  licence "shaderc-$name" "$work/shaderc/third_party/$name"
done
cp "$lib"/*.so "$pack/lib/"
cp "$jars"/*.jar "$pack/lwjgl/"
# Each part: name, version, where its source is and the commit or SHA-256 built.
{
  echo "lwjgl $LWJGL_VERSION $LWJGL_UPSTREAM $LWJGL_UPSTREAM_COMMIT with $LWJGL_REPO $LWJGL_COMMIT over $LWJGL_UPSTREAM_BASE, patch:android/engine/lwjgl-build.diff:sha256:$(sha256sum "$here/lwjgl-build.diff" | cut -d' ' -f1), patch:android/engine/lwjgl-older-mods.diff:sha256:$(sha256sum "$here/lwjgl-older-mods.diff" | cut -d' ' -f1), tree $LWJGL_TREE, the structs' mallocStack and callocStack, tinyfd's old message box and a dlopen that is a call (android/engine/build.sh)"
  echo "openal-soft $OPENAL_TAG $OPENAL_REPO $OPENAL_COMMIT"
  echo "mobileglues - $MG_REPO $MG_COMMIT patch:android/engine/mobileglues.diff:sha256:$(sha256sum "$here/mobileglues.diff" | cut -d' ' -f1)"
  for submodule in "${MG_SUBMODULES[@]}"; do
    read -r path url commit <<< "$submodule"
    echo "mobileglues-$(basename "$path") - $url $commit"
  done
  echo "gl4es - $GL4ES_REPO $GL4ES_COMMIT patch:android/engine/gl4es.diff:sha256:$(sha256sum "$here/gl4es.diff" | cut -d' ' -f1)"
  echo "shaderc $SHADERC_TAG $SHADERC_REPO $SHADERC_COMMIT"
  for dep in "${SHADERC_DEPS[@]}"; do
    read -r name url commit <<< "$dep"
    echo "shaderc-$name - $url $commit"
  done
  echo "spirv-cross - $(read -r _ url commit <<< "${MG_SUBMODULES[1]}"; echo "$url $commit")"
  echo "freetype $(basename "${FREETYPE_URL%% *}") ${FREETYPE_URL%% *} sha256:$FREETYPE_SHA256"
  echo "libffi $(basename "$LIBFFI_URL") $LIBFFI_URL sha256:$LIBFFI_SHA256"
  echo "jna $JNA_TAG $JNA_REPO $JNA_COMMIT native $JNA_NATIVE"
} > "$pack/versions.txt"
name="engine-android-arm64.tar.xz"
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C "$pack" -cf - . |
  xz -9e --threads=1 > "$out/$name"
(cd "$out" && sha256sum "$name" > "$name.sha256")
ls -l "$pack/lib" "$pack/lwjgl" | awk 'NF > 5 {print $5, $NF}'
echo "$name: $(stat -c %s "$out/$name") bytes, sha256 $(cut -d' ' -f1 "$out/$name.sha256")"
