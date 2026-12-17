#!/usr/bin/env bash
# Builds the 64-bit ARM natives of LWJGL 2 that games up to 1.12.2 need on desktop Linux on
# ARM: Mojang ships them for x86 only and LWJGL 2 never had an ARM release.
#   build/lwjgl2-arm/build.sh <work folder> <out folder>
# Makes <out>/lwjgl2-natives-linux-arm64.jar with liblwjgl64.so (LWJGL 2.9.4, the last
# commit of LWJGL/lwjgl) and libopenal64.so (OpenAL Soft), the names LWJGL 2 loads, and
# <out>/SHA256SUMS. Both are built here from their own source, pinned below, with clang
# for aarch64 against the Debian 11 arm64 libraries in debs.txt (glibc 2.31), so the
# result loads on Raspberry Pi OS 11, Asahi and every newer system.
# Needs: a JDK 8 in JAVA_HOME (LWJGL's generator and javah), ant, clang, lld, cmake,
# ninja, git, curl, dpkg-deb, zip and readelf from the build machine. Downloads only the
# pinned sources and packages, each checked against its sum before use.
set -euo pipefail

work="${1:?work folder}"
out="${2:?out folder}"
here=$(cd "$(dirname "$0")" && pwd)

lwjgl_repo=https://github.com/LWJGL/lwjgl
lwjgl_commit=2df01dd762e20ca0871edb75daf670ccacc89b60
openal_version=1.24.3
openal_url="https://openal-soft.org/openal-releases/openal-soft-$openal_version.tar.bz2"
openal_sha256=cb5e6197a1c0da0edcf2a81024953cc8fa8545c3b9474e48c852af709d587892
debian=https://snapshot.debian.org/archive/debian/20241201T000000Z
# The newest glibc the libraries may ask for: Debian 11's.
max_glibc=2.31

: "${JAVA_HOME:?a JDK 8}"
"$JAVA_HOME/bin/javac" -version 2>&1 | grep -q '^javac 1\.8\.' || {
  echo "::error::LWJGL 2's generator needs a JDK 8 in JAVA_HOME" >&2
  exit 2
}
[ -f "$JAVA_HOME/include/jawt.h" ] || {
  echo "::error::the JDK has no jawt.h" >&2
  exit 2
}
for tool in ant clang ld.lld cmake ninja git curl dpkg-deb zip readelf; do
  command -v "$tool" > /dev/null || {
    echo "::error::$tool is missing" >&2
    exit 2
  }
done

rm -rf "$work"
mkdir -p "$work" "$out"
work=$(cd "$work" && pwd)
out=$(cd "$out" && pwd)
target=aarch64-linux-gnu
sysroot="$work/sysroot"

fetch() { # <url> <file>
  curl -fsSL --retry 5 --retry-all-errors --retry-delay 5 --max-time 600 -o "$2" "$1"
}

# The arm64 headers and libraries to build against.
echo "Debian 11 arm64 libraries"
mkdir -p "$work/debs" "$sysroot"
grep -v '^#' "$here/debs.txt" | while read -r sum size path; do
  [[ "$path" =~ ^pool/main/[a-z0-9]+/[a-z0-9.+-]+/[a-z0-9.+-]+_[A-Za-z0-9.+~:%-]+_(arm64|all)\.deb$ ]] || {
    echo "::error::not a Debian package path: $path" >&2
    exit 1
  }
  file="$work/debs/$(basename "$path")"
  fetch "$debian/$path" "$file"
  [ "$(stat -c %s "$file")" = "$size" ] || {
    echo "::error::$(basename "$path") has another size" >&2
    exit 1
  }
  echo "$sum  $file" | sha256sum -c --quiet - || {
    echo "::error::$(basename "$path") has another sum" >&2
    exit 1
  }
  dpkg-deb -x "$file" "$sysroot"
done
# Debian's links point at /lib and /usr/lib of the machine they are installed on: point
# them into the sysroot instead.
find "$sysroot" -type l -lname '/*' | while read -r link; do
  to="$sysroot$(readlink "$link")"
  ln -sfn "$(realpath -m --relative-to="$(dirname "$link")" "$to")" "$link"
done

flags=(--target="$target" --sysroot="$sysroot" -fuse-ld=lld)

# LWJGL 2: its Java generator writes the OpenGL, OpenAL and OpenCL bindings' C files and
# javah their headers; the C build then follows platform_build/linux_ant/build.xml.
echo "LWJGL $lwjgl_commit"
src="$work/lwjgl"
git -c core.hooksPath=/dev/null init --quiet "$src"
git -c core.hooksPath=/dev/null -C "$src" fetch --quiet --depth 1 "$lwjgl_repo" "$lwjgl_commit"
git -c core.hooksPath=/dev/null -C "$src" checkout --quiet --force FETCH_HEAD
[ "$(git -C "$src" rev-parse HEAD)" = "$lwjgl_commit" ] || {
  echo "::error::LWJGL is not the pinned commit" >&2
  exit 1
}
(cd "$src" && ant -q generate-all compile headers)
native="$src/src/native"
mkdir -p "$work/lwjgl-o"
(
  cd "$work/lwjgl-o"
  clang "${flags[@]}" -O2 -Wall -c -fPIC -std=c99 -pthread -w \
    -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" \
    -I"$native/common" -I"$native/common/opengl" -I"$native/linux" -I"$native/linux/opengl" \
    "$native"/common/*.c "$native"/common/opengl/*.c "$native"/generated/openal/*.c \
    "$native"/generated/opencl/*.c "$native"/generated/opengl/*.c \
    "$native"/linux/*.c "$native"/linux/opengl/*.c
)
mkdir -p "$work/natives"
# libjawt, which LWJGL's display calls, is the JDK's own and found beside the JVM when
# the game runs (as with Mojang's x64 natives): linked against a stand-in with its name.
mkdir -p "$work/jawt"
printf 'int JAWT_GetAWT(void *env, void *awt) { return 0; }\n' > "$work/jawt/jawt.c"
clang "${flags[@]}" -shared -Wl,-soname,libjawt.so -o "$work/jawt/libjawt.so" "$work/jawt/jawt.c"
clang "${flags[@]}" -shared -O2 -Wl,--version-script="$native/linux/lwjgl.map" \
  -Wl,--build-id=none -o "$work/natives/liblwjgl64.so" "$work"/lwjgl-o/*.o \
  -lm -lX11 -lXext -lXcursor -lXrandr -lXxf86vm -lpthread -L"$work/jawt" -ljawt

# OpenAL Soft, as libopenal64.so: LWJGL 2 looks for it beside liblwjgl64.so. ALSA and
# PulseAudio (PipeWire answers as PulseAudio), both loaded when it starts.
echo "OpenAL Soft $openal_version"
fetch "$openal_url" "$work/openal.tar.bz2"
echo "$openal_sha256  $work/openal.tar.bz2" | sha256sum -c --quiet - || {
  echo "::error::OpenAL Soft has another sum" >&2
  exit 1
}
mkdir -p "$work/openal"
tar -xjf "$work/openal.tar.bz2" -C "$work/openal" --strip-components=1
cat > "$work/toolchain.cmake" << EOF
set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR aarch64)
set(CMAKE_SYSROOT "$sysroot")
set(CMAKE_C_COMPILER clang)
set(CMAKE_CXX_COMPILER clang++)
set(CMAKE_C_COMPILER_TARGET $target)
set(CMAKE_CXX_COMPILER_TARGET $target)
set(CMAKE_EXE_LINKER_FLAGS_INIT -fuse-ld=lld)
set(CMAKE_SHARED_LINKER_FLAGS_INIT "-fuse-ld=lld -static-libstdc++ -static-libgcc -Wl,--build-id=none")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
EOF
cmake -S "$work/openal" -B "$work/openal-b" -G Ninja --log-level=WARNING \
  -DCMAKE_TOOLCHAIN_FILE="$work/toolchain.cmake" -DCMAKE_BUILD_TYPE=Release \
  -DALSOFT_UTILS=OFF -DALSOFT_EXAMPLES=OFF -DALSOFT_TESTS=OFF -DALSOFT_INSTALL=OFF \
  -DALSOFT_NO_CONFIG_UTIL=ON -DALSOFT_EAX=OFF \
  -DALSOFT_BACKEND_ALSA=ON -DALSOFT_REQUIRE_ALSA=ON \
  -DALSOFT_BACKEND_PULSEAUDIO=ON -DALSOFT_REQUIRE_PULSEAUDIO=ON \
  -DALSOFT_BACKEND_PIPEWIRE=OFF -DALSOFT_BACKEND_JACK=OFF -DALSOFT_BACKEND_OSS=OFF \
  -DALSOFT_BACKEND_SNDIO=OFF -DALSOFT_BACKEND_PORTAUDIO=OFF -DALSOFT_BACKEND_SDL2=OFF \
  -DALSOFT_BACKEND_SDL3=OFF -DALSOFT_BACKEND_WAVE=OFF
ninja -C "$work/openal-b" > /dev/null
cp "$(readlink -f "$work/openal-b/libopenal.so")" "$work/natives/libopenal64.so"

# Checks: 64-bit ARM, nothing newer than Debian 11's glibc, only system libraries.
for lib in "$work"/natives/*.so; do
  name=$(basename "$lib")
  llvm-strip --strip-unneeded "$lib" 2> /dev/null || strip --strip-unneeded "$lib" 2> /dev/null || true
  readelf -h "$lib" | grep -q 'Machine:.*AArch64' || {
    echo "::error::$name is not for 64-bit ARM" >&2
    exit 1
  }
  newest=$(readelf -V "$lib" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
  [ "$(printf '%s\n%s\n' "$newest" "$max_glibc" | sort -V | tail -1)" = "$max_glibc" ] || {
    echo "::error::$name needs glibc $newest" >&2
    exit 1
  }
  needs=$(readelf -d "$lib" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | tr '\n' ' ')
  for need in $needs; do
    case "$need" in
      libc.so.6 | libm.so.6 | libdl.so.2 | libpthread.so.0 | librt.so.1 | ld-linux-aarch64.so.1) ;;
      libX11.so.6 | libXext.so.6 | libXcursor.so.1 | libXrandr.so.2 | libXxf86vm.so.1 | libjawt.so) ;;
      *)
        echo "::error::$name needs $need" >&2
        exit 1
        ;;
    esac
  done
  echo "$name: $(stat -c %s "$lib") bytes, glibc $newest, needs $needs"
done

# Packed the same way every time.
jar="$out/lwjgl2-natives-linux-arm64.jar"
rm -f "$jar"
touch -h -d '1980-01-01 00:00:00 UTC' "$work"/natives/*.so
(cd "$work/natives" && TZ=UTC zip -q -X -D "$jar" libopenal64.so liblwjgl64.so)
(cd "$out" && sha256sum "$(basename "$jar")" > SHA256SUMS)
cat "$out/SHA256SUMS"
