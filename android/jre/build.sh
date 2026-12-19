#!/usr/bin/env bash
# Builds a Java runtime the Android launcher runs the game with (stage 3 in
# 8, 17 and 21 for): OpenJDK from its own source at a pinned tag, with the Android patch
# set beside this script, cross-compiled for 64-bit ARM with the NDK, cut to the modules a
# game needs with jlink, stripped and packed reproducibly.
#   android/jre/build.sh <major> <work folder> <out folder>
# Needs: the pinned NDK in NDK_HOME (build/android-sdk.sh), a boot JDK of the same or
# the previous major in BOOT_JDK, git, autoconf, make, zip, and the X11, fontconfig and
# CUPS headers of the build machine (Ubuntu: libx11-dev libxext-dev libxrender-dev
# libxrandr-dev libxtst-dev libxt-dev libfontconfig1-dev libcups2-dev libasound2-dev).
# Downloads only OpenJDK's source; freetype is OpenJDK's bundled copy.
#
# The patch set (<major>/android.diff) comes from the PojavLauncher lineage's
# angelauramc-openjdk-build: it changes OpenJDK's own
# files, under OpenJDK's licence (GPL-2.0 with the Classpath Exception).
set -euo pipefail

major="${1:?major version}"
work="${2:?work folder}"
out="${3:?out folder}"
here=$(cd "$(dirname "$0")" && pwd)

# The newest GA tag of each line when it was pinned (2026-11-14: the October 2026 updates).
# 8 has a build of its own (8/build.sh): OpenJDK 8 has no jlink and builds differently.
case "$major" in
  8)
    exec "$here/8/build.sh" "$work" "$out"
    ;;
  17)
    repo=https://github.com/openjdk/jdk17u
    tag=jdk-17.0.21-ga
    commit=e8adc958475b92b9f251145c6ce20532be16d806
    ;;
  21)
    repo=https://github.com/openjdk/jdk21u
    tag=jdk-21.0.13-ga
    commit=ba94eace682733f66e623c089bcafcf4a1b8e39c
    ;;
  25)
    repo=https://github.com/openjdk/jdk25u
    tag=jdk-25.0.5-ga
    commit=fda231468e56663992785ec199a6efb8eca3cc7a
    ;;
  *)
    echo "::error::no pinned OpenJDK for $major" >&2
    exit 2
    ;;
esac
: "${NDK_HOME:?the NDK (build/android-sdk.sh)}"
: "${BOOT_JDK:?a boot JDK}"

# Android 8.0 (API 26), as the app's minSdk.
api=26
target=aarch64-linux-android
toolchain="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
[ -x "$toolchain/bin/${target}${api}-clang" ] || {
  echo "::error::no NDK clang for $target$api" >&2
  exit 2
}
mkdir -p "$work" "$out"
work=$(cd "$work" && pwd)
out=$(cd "$out" && pwd)

# 1. OpenJDK's source at the pinned commit, with the patch set; every hunk must apply.
# A clone left in the work folder is reused only with its hooks off; CI builds in a new
# folder each time.
src="$work/openjdk-$major"
if [ ! -d "$src/.git" ]; then
  git -c core.hooksPath=/dev/null clone --quiet --depth 1 --branch "$tag" "$repo" "$src"
fi
git -c core.hooksPath=/dev/null -C "$src" fetch --quiet --depth 1 origin "refs/tags/$tag:refs/tags/$tag"
[ "$(git -c core.hooksPath=/dev/null -C "$src" rev-parse "$tag^{commit}")" = "$commit" ] || {
  echo "::error::$tag is not the pinned commit" >&2
  exit 1
}
git -c core.hooksPath=/dev/null -C "$src" checkout --quiet --force "$commit"
git -c core.hooksPath=/dev/null -C "$src" clean --quiet -fdx
git -c core.hooksPath=/dev/null -C "$src" apply --whitespace=nowarn "$here/$major/android.diff"
# Ours: links and folders the game opens go to the game screen, not to a program the
# phone would refuse to start (AndroidOpen).
git -c core.hooksPath=/dev/null -C "$src" apply --whitespace=nowarn "$here/$major/open.diff"
# OpenJDK asks Linux linkers for DT_RPATH (--disable-new-dtags); Android's linker reads
# only DT_RUNPATH, so the runtime's programs and libraries ask for that instead.
m4="$src/make/autoconf/flags-cflags.m4"
grep -q -- '--disable-new-dtags' "$m4" || { echo "no --disable-new-dtags in $m4" >&2; exit 1; }
sed -i 's/--disable-new-dtags/--enable-new-dtags/g' "$m4"

# 2. A sysroot of the NDK's with the build machine's X11, fontconfig and CUPS headers,
# which OpenJDK's configure wants even for a headless build. Our copy, not the NDK's.
sysroot="$work/sysroot"
rm -rf "$sysroot"
cp -a "$toolchain/sysroot" "$sysroot"
inc="$sysroot/usr/include"
for dir in X11 fontconfig cups; do
  [ -d "/usr/include/$dir" ] || {
    echo "::error::/usr/include/$dir is missing: install the build machine's headers" >&2
    exit 2
  }
  cp -a "/usr/include/$dir" "$inc/"
done

# OpenJDK takes the compiler for a GCC (its configure looks for "Free Software Foundation"
# in --version): a wrapper answers that and drops the two GCC-only flags.
bin="$work/bin"
mkdir -p "$bin"
for tool in clang clang++; do
  cat > "$bin/$target-$tool" <<EOF
#!/usr/bin/env bash
if [ "\${1:-}" = --version ]; then
  echo "$target-gcc (GCC) 4.9 20140827 (prerelease)"
  echo "Copyright (C) 2014 Free Software Foundation, Inc."
  exit 0
fi
args=()
for arg in "\$@"; do
  case "\$arg" in
    -fno-var-tracking-assignments | -fno-lifetime-dse) ;;
    *) args+=("\$arg") ;;
  esac
done
exec "$toolchain/bin/${target}${api}-$tool" --sysroot="$sysroot" -Wno-unknown-warning-option "\${args[@]}"
EOF
  chmod +x "$bin/$target-$tool"
done
# Bionic has these in libc: empty archives keep OpenJDK's link lines as they are.
dummy="$work/dummy-libs"
rm -rf "$dummy"
mkdir -p "$dummy"
for lib in pthread rt thread_db; do
  "$toolchain/bin/llvm-ar" cr "$dummy/lib$lib.a"
done

# 3. Configure and build the JDK image. zlib is OpenJDK's own (bundled), not the phone's:
# a phone's libz may compress the same bytes otherwise, and a mod loader's installer
# checks the jars it writes against the checksums made on a computer (stage 13).
cflags="-O3 -DANDROID -D__ANDROID__=1 -DLE_STANDALONE -Wno-int-conversion"
cflags+=" -Wno-error=implicit-function-declaration -I$inc -I$inc/$target"
# Android's linker reads only DT_RUNPATH ($ORIGIN included, from API 24) and ignores the
# older DT_RPATH: without new tags bin/java cannot find lib/libjli.so (see step 1 too).
ldflags="-L$dummy -lc++abi -Wl,--enable-new-dtags"
# HotSpot's version script in 17 and 21 still names symbols the compiler no longer
# emits (a local class's vtable), which lld refuses unless told otherwise; 25's does not.
[ "$major" -ge 25 ] || ldflags+=" -Wl,--undefined-version"
# 17's configure refuses --build beside --openjdk-target; 21 and 25 take it.
build_flag=()
[ "$major" -lt 21 ] || build_flag=(--build=x86_64-unknown-linux-gnu)
cd "$src"
CC="$bin/$target-clang" CXX="$bin/$target-clang++" \
  bash ./configure \
  --openjdk-target="$target" \
  "${build_flag[@]}" \
  --with-boot-jdk="$BOOT_JDK" \
  --with-toolchain-type=gcc \
  --with-sysroot="$sysroot" \
  --with-extra-cflags="$cflags" \
  --with-extra-cxxflags="$cflags" \
  --with-extra-ldflags="$ldflags" \
  --with-freetype=bundled \
  --with-zlib=bundled \
  --with-cups-include="$inc" \
  --with-fontconfig-include="$inc" \
  --x-includes="$inc/X11" \
  --x-libraries=/usr/lib \
  --disable-precompiled-headers \
  --disable-warnings-as-errors \
  --enable-headless-only=yes \
  --with-jvm-variants=server \
  --with-jvm-features=-dtrace,-zero,-vm-structs,-epsilongc \
  --with-native-debug-symbols=none \
  --with-debug-level=release \
  --with-vendor-name="launcher" \
  --with-version-opt=android \
  AR="$toolchain/bin/llvm-ar" \
  NM="$toolchain/bin/llvm-nm" \
  OBJCOPY="$toolchain/bin/llvm-objcopy" \
  STRIP="$toolchain/bin/llvm-strip" \
  > "$work/configure-$major.log" 2>&1 || {
  tail -60 "$work/configure-$major.log"
  exit 1
}
build="$src/build/linux-aarch64-server-release"
make -C "$build" JOBS="$(nproc)" images > "$work/make-$major.log" 2>&1 || {
  tail -80 "$work/make-$major.log"
  exit 1
}

# 4. The runtime the game needs (java.se, plus what mods and the game's libraries reach
# for), stripped, without man pages or headers.
jre="$work/jre-$major"
rm -rf "$jre"
# jlink spells "no compression" zip-0 from 21, 0 before.
compress=zip-0
[ "$major" -ge 21 ] || compress=0
"$build/buildjdk/jdk/bin/jlink" \
  --module-path="$build/images/jdk/jmods" \
  --add-modules java.se,jdk.charsets,jdk.crypto.cryptoki,jdk.crypto.ec,jdk.dynalink,jdk.httpserver,jdk.jfr,jdk.localedata,jdk.management,jdk.management.jfr,jdk.naming.dns,jdk.net,jdk.nio.mapmode,jdk.security.auth,jdk.security.jgss,jdk.unsupported,jdk.xml.dom,jdk.zipfs,jdk.incubator.vector \
  --strip-native-debug-symbols="objcopy=$toolchain/bin/llvm-objcopy" \
  --no-man-pages \
  --no-header-files \
  --compress="$compress" \
  --output "$jre"
find "$jre" -name '*.so' -exec "$toolchain/bin/llvm-strip" --strip-unneeded {} +
# Every program and library finds its neighbours through DT_RUNPATH, never DT_RPATH.
while IFS= read -r -d '' elf; do
  if ! head -c 4 "$elf" | grep -q 'ELF'; then continue; fi
  dynamic="$("$toolchain/bin/llvm-readelf" -d "$elf")"
  if grep -q '(RPATH)' <<< "$dynamic"; then
    echo "${elf#"$jre"/} has DT_RPATH, which Android ignores" >&2
    exit 1
  fi
  # Only places beside the runtime itself: a folder of the build machine or the phone
  # in RUNPATH would let a library there stand in for ours.
  runpath="$(sed -n 's/.*(RUNPATH).*\[\(.*\)\]$/\1/p' <<< "$dynamic")"
  IFS=: read -r -a entries <<< "$runpath"
  for entry in "${entries[@]}"; do
    if [[ "$entry" != '$ORIGIN' && "$entry" != '$ORIGIN/'* ]]; then
      echo "${elf#"$jre"/} has a RUNPATH entry outside \$ORIGIN: $entry" >&2
      exit 1
    fi
  done
done < <(find "$jre/bin" "$jre/lib" -type f -print0)
if ! "$toolchain/bin/llvm-readelf" -d "$jre/bin/java" | grep -q '(RUNPATH).*\$ORIGIN'; then
  echo "bin/java has no DT_RUNPATH with \$ORIGIN: it would not find libjli.so" >&2
  exit 1
fi

# 5. Packed the same way every time: sorted, fixed time and owner. jlink links each
# module's legal files to java.base's; they go in as files, since Windows' tar on the phone
# lab (and some unpackers on phones) cannot make links.
name="jre-$major-android-arm64.tar.xz"
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --dereference -C "$jre" -cf - . |
  xz -9e --threads=1 > "$out/$name"
(cd "$out" && sha256sum "$name" > "$name.sha256")
echo "$name: $(stat -c %s "$out/$name") bytes, sha256 $(cut -d' ' -f1 "$out/$name.sha256")"
