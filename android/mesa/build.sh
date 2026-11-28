#!/usr/bin/env bash
# Builds Mesa for the Android launcher (stage 8):
# Turnip, Mesa's Vulkan driver for Adreno GPUs, on Qualcomm's own kernel driver (KGSL), and
# zink, Mesa's OpenGL on Vulkan, with Mesa's EGL. The patches in patches/ make zink run on
# a phone, which has no DRM node: EGL starts zink with no device, and zink loads our
# Turnip itself, from the path in ZINK_ICD_PATH, without Android's Vulkan loader.
# Everything comes from Mesa's release tarball at the pinned version and SHA-256 below;
# meson runs with downloads off, so nothing else is fetched.
#   android/mesa/build.sh <work folder> <out folder>
# Needs: the pinned NDK in NDK_HOME (build/android-sdk.sh), meson 1.5 or newer, ninja,
# python3 with mako and yaml, bison, flex, glslangValidator, curl, xz.
# Writes <out>/mesa-android-arm64.tar.xz and its .sha256: lib/ (libEGL_mesa.so,
# libgallium_dri.so, libvulkan_freedreno.so, libhardware.so, libc++_shared.so) and
# check/zinkcheck, the phone lab's check (check/zinkcheck.c).
set -euo pipefail

work="${1:?work folder}"
out="${2:?out folder}"
here=$(cd "$(dirname "$0")" && pwd)
: "${NDK_HOME:?the NDK (build/android-sdk.sh)}"

# The pin. Mesa is MIT (its lists the few files under other licences:
# none of them is in the drivers built here). 26.3.0 is the first release that knows the
# Adreno 720 (the lab's Honor 200).
MESA_VERSION=26.3.0
MESA_URL="https://archive.mesa3d.org/mesa-$MESA_VERSION.tar.xz"
MESA_SHA256=91d729aa68bb89e4ec857841300bbe922bcb3e52b1f97566ca83930d3b28343a
# The tarball's .sig is signed by the release maintainer's key, 71C4 B756 20BC 7570 8B4B
# DB25 4C95 FAAB 3EB0 73EC (Mesa's): a new version's
# tarball is checked against that key before its sum goes here.
# Android 10 (API 29): AHardwareBuffer and sync files as Mesa's Android code uses them.
# Phones on 8 and 9 keep the phone's own drivers.
api=29

toolchain="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
for tool in meson ninja bison flex glslangValidator; do
  command -v "$tool" > /dev/null || { echo "build.sh: $tool is missing" >&2; exit 1; }
done
python3 -c 'import mako, yaml' || { echo "build.sh: python3 needs mako and yaml" >&2; exit 1; }

rm -rf "$work"
mkdir -p "$work" "$out"
work=$(cd "$work" && pwd)
out=$(cd "$out" && pwd)

curl -sSfL --retry 4 -o "$work/mesa.tar.xz" "$MESA_URL"
echo "$MESA_SHA256  $work/mesa.tar.xz" | sha256sum -c --quiet
tar -xJf "$work/mesa.tar.xz" -C "$work"
src="$work/mesa-$MESA_VERSION"
# Every patch must apply exactly, with no fuzz.
for patch in "$here"/patches/*.patch; do
  patch -d "$src" -p1 -F0 --no-backup-if-mismatch < "$patch"
done

cat > "$work/cross.ini" <<EOF
[binaries]
c = '$toolchain/bin/aarch64-linux-android$api-clang'
cpp = '$toolchain/bin/aarch64-linux-android$api-clang++'
ar = '$toolchain/bin/llvm-ar'
strip = '$toolchain/bin/llvm-strip'
pkg-config = 'false'

[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'armv8'
endian = 'little'
EOF

# Only what the phone needs: zink and Turnip on KGSL, Mesa's EGL for desktop OpenGL, and
# none of the optional libraries (Android's stubs stand in for its own system libraries
# at link time, android-stub).
meson setup "$work/build" "$src" --cross-file "$work/cross.ini" --wrap-mode=nodownload \
  -Dbuildtype=release -Db_ndebug=true -Dstrip=true \
  -Dplatforms=android -Dplatform-sdk-version=$api -Dandroid-stub=true \
  -Dandroid-libbacktrace=disabled -Dandroid-libperfetto=disabled \
  -Dgallium-drivers=zink -Dvulkan-drivers=freedreno -Dfreedreno-kmds=kgsl \
  -Degl=enabled -Degl-lib-suffix=_mesa -Dgles1=disabled -Dgles2=disabled -Dglx=disabled \
  -Dgbm=disabled -Dllvm=disabled -Dshared-llvm=disabled -Dzstd=disabled -Dexpat=disabled \
  -Dxmlconfig=disabled -Dvalgrind=disabled -Dlibunwind=disabled -Dlmsensors=disabled \
  -Dtools=[] -Dvulkan-layers=[] -Dbuild-tests=false
ninja -C "$work/build"

stage="$work/stage"
mkdir -p "$stage/lib" "$stage/check"
cp "$work/build/src/egl/libEGL_mesa.so" \
  "$work/build/src/gallium/targets/dri/libgallium_dri.so" \
  "$work/build/src/freedreno/vulkan/libvulkan_freedreno.so" \
  "$toolchain/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" \
  "$stage/lib/"
"$toolchain/bin/aarch64-linux-android$api-clang" -O2 -Wall -Wextra -Werror -shared -fPIC \
  -Wl,-soname,libhardware.so -o "$stage/lib/libhardware.so" "$here/hardware.c"
"$toolchain/bin/aarch64-linux-android$api-clang" -O2 -Wall -Wextra -Werror \
  -o "$stage/check/zinkcheck" "$here/check/zinkcheck.c" -ldl -lmediandk -lnativewindow
"$toolchain/bin/llvm-strip" "$stage/lib/libhardware.so" "$stage/check/zinkcheck"

# zink loads Turnip as an ICD, with no Vulkan loader (patches 03 and 04): Turnip must export
# the ICD's entry point, which Mesa's Android build otherwise hides behind the HAL module.
if ! "$toolchain/bin/llvm-readelf" --dyn-syms "$stage/lib/libvulkan_freedreno.so" |
  grep -w vk_icdGetInstanceProcAddr > /dev/null; then
  echo "build.sh: libvulkan_freedreno.so does not export vk_icdGetInstanceProcAddr" >&2
  exit 1
fi

# Every library must need only what an app may load: Android's public libraries and the
# ones in lib/ itself.
public=" libc.so libm.so libdl.so liblog.so libz.so libsync.so libnativewindow.so libandroid.so libmediandk.so libvulkan.so "
for library in "$stage"/lib/*.so "$stage/check/zinkcheck"; do
  for needed in $("$toolchain/bin/llvm-readelf" -d "$library" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
    if [[ "$public" != *" $needed "* && ! -f "$stage/lib/$needed" ]]; then
      echo "build.sh: $(basename "$library") needs $needed, which an app cannot load" >&2
      exit 1
    fi
  done
done

cp "$src/docs/license.rst" "$stage/LICENSE-mesa.rst"
echo "Mesa $MESA_VERSION ($MESA_SHA256) with android/mesa/patches" > "$stage/VERSION"
tar -cJf "$out/mesa-android-arm64.tar.xz" -C "$stage" --owner=0 --group=0 --sort=name \
  --mtime=@0 .
(cd "$out" && sha256sum mesa-android-arm64.tar.xz > mesa-android-arm64.tar.xz.sha256)
ls -l "$stage/lib" "$stage/check"
cat "$out/mesa-android-arm64.tar.xz.sha256"
