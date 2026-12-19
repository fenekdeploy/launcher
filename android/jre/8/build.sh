#!/usr/bin/env bash
# Builds Java 8 for the Android launcher (stage 1):
# OpenJDK 8 from its own source at a pinned tag, with the Android patch set beside this
# script, cross-compiled for 64-bit ARM with the NDK, stripped and packed reproducibly.
# The games that start through Mojang's launchwrapper (Forge 1.6.4–1.12.2, OptiFine on its
# own, LiteLoader, versions before 1.6) need Java 8's class loader and run on this one.
#   android/jre/8/build.sh <work folder> <out folder>
# Called by android/jre/build.sh 8. Needs: the pinned NDK in NDK_HOME
# (build/android-sdk.sh), a JDK 8 in BOOT_JDK (OpenJDK 8 builds only with 7 or 8), git,
# autoconf, make, zip, xz, curl and the X11, fontconfig and CUPS headers of the build
# machine (the same packages as android/jre/build.sh). Downloads OpenJDK's source and
# FreeType's release, both pinned.
#
# The patch set (8/android.diff) is jdk8u_android.diff and jdk8u_android_main.diff of the
# PojavLauncher lineage's angelauramc-openjdk-build, branch buildjre8 at f03a5a0, without
# its one hunk that never applies to 8u (common/autoconf/flags.m4, a C++ standard the
# generated configure never reads). Nearly all of its lines are ICU's own headers, which
# OpenJDK 8 leaves out and bionic lacks. It changes OpenJDK's own files, under OpenJDK's
# licence (GPL-2.0 with the Classpath Exception).
set -euo pipefail

work="${1:?work folder}"
out="${2:?out folder}"
here=$(cd "$(dirname "$0")" && pwd)

# The patch set's own builds stop at 8u482: from 8u492 configure refuses a GCC older than
# 5 for aarch64 (openjdk/jdk8u ffdc8d8, JDK-8360869), and they build with NDK r10e's GCC
# 4.9. Ours builds with clang, which that bug never touched; the wrapper below calls
# itself GCC 5.5. Java 8 runs only the game on a phone.
repo=https://github.com/openjdk/jdk8u
tag=jdk8u492-ga
commit=24fbffc3f77f72e322a962c2c9eb7ba538eb52e1
update=492
# FreeType, which OpenJDK 8 does not carry: the release tarball, the same bytes on
# download.savannah.gnu.org and SourceForge when the sum was taken (2026-11-14).
# Its .sig is Werner Lemberg's (FreeType's maintainer), key
# E306 7470 7856 409F F194  8010 BE6C 3AAC 63AD 8E3F: check it with the next version's sum.
freetype_version=2.15.0
freetype_sha256=93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5
freetype_url="https://download.savannah.gnu.org/releases/freetype/freetype-$freetype_version.tar.xz"

: "${NDK_HOME:?the NDK (build/android-sdk.sh)}"
: "${BOOT_JDK:?a JDK 8}"
"$BOOT_JDK/bin/java" -version 2>&1 | grep -q 'version "1\.8\.' || {
  echo "::error::BOOT_JDK must be a JDK 8" >&2
  exit 2
}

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
# OpenJDK's build reads these from the environment and must not get the runner's.
unset JAVA_HOME CLASSPATH JAVA_TOOL_OPTIONS _JAVA_OPTIONS JDK_JAVA_OPTIONS

# 1. OpenJDK's source at the pinned commit, with the patch set; every hunk must apply.
src="$work/openjdk-8"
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
git -c core.hooksPath=/dev/null -C "$src" apply --whitespace=nowarn "$here/android.diff"
# Ours: links and folders the game opens go to the game screen, not to a program the
# phone would refuse to start (AndroidOpen).
git -c core.hooksPath=/dev/null -C "$src" apply --whitespace=nowarn "$here/open.diff"
# Our changes on top. The patch set's iconv was written for the old NDK, whose C++98
# headers still declared mbrtoc32 and c32rtomb; today's only do so from C++11, where
# char16_t and char32_t are keywords. So that one library builds as C++11, without the
# two typedefs it carried for them.
iconv="$src/jdk/src/share/tinyiconv/iconv.cpp"
corelibs="$src/jdk/make/lib/CoreLibraries.gmk"
[ "$(grep -c '^typedef uint\(32\|16\)_t char\(32\|16\)_t;$' "$iconv")" = 2 ] &&
  [ "$(grep -c '^        -I\$(JDK_TOPDIR)/src/share/tinyiconv, \\$' "$corelibs")" = 1 ] || {
  echo "the iconv lines have moved" >&2
  exit 1
}
sed -i '/^typedef uint\(32\|16\)_t char\(32\|16\)_t;$/d' "$iconv"
sed -i 's|^        -I\$(JDK_TOPDIR)/src/share/tinyiconv, \\$|        -I$(JDK_TOPDIR)/src/share/tinyiconv -std=gnu++11, \\|' "$corelibs"
# The two libraries linked against it wait for it, which a parallel build otherwise
# does not promise.
servlibs="$src/jdk/make/lib/ServiceabilityLibraries.gmk"
[ "$(grep -c '^BUILD_LIBRARIES += \$(BUILD_LIBNPT)$' "$corelibs")" = 1 ] &&
  [ "$(grep -c '^\$(BUILD_LIBINSTRUMENT): \$(BUILD_LIBJAVA)$' "$servlibs")" = 1 ] || {
  echo "the libraries using iconv have moved" >&2
  exit 1
}
sed -i 's|^BUILD_LIBRARIES += \$(BUILD_LIBNPT)$|&\n$(BUILD_LIBNPT): $(BUILD_LIBTINYICONV)|' "$corelibs"
sed -i 's|^\$(BUILD_LIBINSTRUMENT): \$(BUILD_LIBJAVA)$|&\n$(BUILD_LIBINSTRUMENT): $(BUILD_LIBTINYICONV)|' "$servlibs"
# The patch set links the font library against libawt_headless on Linux too, which
# OpenJDK waits for on Solaris and AIX only.
awt2d="$src/jdk/make/lib/Awt2dLibraries.gmk"
[ "$(grep -c '^\$(BUILD_LIBFONTMANAGER): \$(BUILD_LIBAWT)$' "$awt2d")" = 1 ] || {
  echo "the font library's dependencies have moved" >&2
  exit 1
}
sed -i 's|^\$(BUILD_LIBFONTMANAGER): \$(BUILD_LIBAWT)$|&\n$(BUILD_LIBFONTMANAGER): $(BUILD_LIBAWT_HEADLESS)|' "$awt2d"
# ArrayAllocator's free() is defined only in allocation.inline.hpp, yet its inline
# destructor calls it everywhere a BitMap goes away. Clang inlines the one copy bitMap.cpp
# makes and keeps none, so the library would ask the phone for it: bitMap.cpp now makes it
# for good.
bitmap="$src/hotspot/src/share/vm/utilities/bitMap.cpp"
grep -q '^#include "memory/allocation.inline.hpp"$' "$bitmap" || {
  echo "bitMap.cpp no longer includes allocation.inline.hpp" >&2
  exit 1
}
printf '\n// Our build (android/jre/8/build.sh): one copy for every BitMap.\ntemplate class ArrayAllocator<BitMap::bm_word_t, mtInternal>;\n' >> "$bitmap"
# The table of aarch64 logical immediates is built with shifts by 64 (and an int by
# 32), which C++ leaves undefined. Clang at -O3 then builds an empty table, and the VM
# stops on its first stub ("Field too big for insn" in Assembler::andr). Later OpenJDK
# returns early for a 64-bit field, as here; the table then matches a -O0 build.
imm="$src/hotspot/src/cpu/aarch64/vm/immediate_aarch64.cpp"
[ "$(grep -c '^  u_int64_t mask = ones(nbits);$' "$imm")" = 1 ] &&
  [ "$(grep -c '^    u_int64_t or_bits_top = (0 << nbits) | or_bits_sub;$' "$imm")" = 1 ] || {
  echo "immediate_aarch64.cpp has changed" >&2
  exit 1
}
sed -i -e 's#^  u_int64_t mask = ones(nbits);$#  if (nbits == 64) {\n    return bits;\n  }\n&#' \
  -e 's#^    u_int64_t or_bits_top = (0 << nbits) | or_bits_sub;$#    u_int64_t or_bits_top = or_bits_sub;#' "$imm"
# From Android 11 the heap hands out pointers with a tag in the top byte. HotSpot 8
# builds the address of the heap's top into its code with adrp and movk, which take 48
# bits, so the interpreter stops ("Field too big for insn" in MacroAssembler::adrp).
# Later OpenJDK loads such addresses whole. os::init, the first step of making the VM,
# now turns the tags off for the rest of the process: bionic allows this one way, and
# memory handed out before still frees. Android before 11 ignores the call. A game
# process runs one VM and ends with it (_exit in android/game/host/gamehost.c), so a later
# run on 17, 21 or 25 starts with tags again.
# AWT's library loads its X11 part unless AWT is headless. A phone has no X11 (that part
# is dropped below), and Caciocavallo, the AWT of the applets before 1.6, draws in Java
# with the headless part's loops: on Android it is always that one.
awtload="$src/jdk/src/solaris/native/sun/awt/awt_LoadLibrary.c"
[ "$(grep -c '^    if (AWTIsHeadless()) {$' "$awtload")" = 1 ] || {
  echo "awt_LoadLibrary.c's choice of library has changed" >&2
  exit 1
}
sed -i 's#^    if (AWTIsHeadless()) {$#\#ifdef __ANDROID__\n    /* Our build (android/jre/8/build.sh): no X11 on a phone. */\n    if (1) {\n\#else\n&\n\#endif#' "$awtload"
# Not headless, AWT's classes ask for their native IDs (initIDs) when they load, and on
# Linux 23 of them live in the X11 part only, as do AWTEvent.nativeSetSource,
# Cursor.finalizeImpl and SunToolkit.closeSplashScreen (a shown window closes the splash
# screen, which a phone never has). Caciocavallo's peers never use what those keep, so on
# Android libawt carries empty ones and exports them: every Java_ name that a Linux
# JDK 8's libawt_xawt.so exports and its libawt.so and libawt_headless.so do not, but
# for the X11, GTK, GLX, XRender and printing classes, which our toolkit never loads.
awt_ids=(AWTEvent Button Checkbox Component Container Cursor Dialog Event FileDialog Frame
  Insets KeyboardFocusManager MenuComponent MenuItem Menu ScrollPane Scrollbar TextArea
  TextField TrayIcon Window event_InputEvent event_KeyEvent)
awtmap="$src/jdk/make/mapfiles/libawt/mapfile-vers"
[ "$(grep -c $'^\t\tJNI_OnLoad;$' "$awtmap")" = 1 ] &&
  ! grep -q 'Java_java_awt_Component_initIDs' "$awtmap" || {
  echo "libawt's map file has changed" >&2
  exit 1
}
{
  printf '\n#ifdef __ANDROID__\n/* Our build (android/jre/8/build.sh): what the X11 part keeps. */\n'
  for id in "${awt_ids[@]}"; do
    printf 'JNIEXPORT void JNICALL Java_java_awt_%s_initIDs(JNIEnv *env, jclass cls) {}\n' "$id"
  done
  printf 'JNIEXPORT void JNICALL Java_java_awt_AWTEvent_nativeSetSource(JNIEnv *env, jobject self, jobject source) {}\n'
  printf 'JNIEXPORT void JNICALL Java_java_awt_Cursor_finalizeImpl(JNIEnv *env, jclass cls, jlong data) {}\n'
  printf 'JNIEXPORT void JNICALL Java_sun_awt_SunToolkit_closeSplashScreen(JNIEnv *env, jclass cls) {}\n'
  printf '#endif\n'
} >> "$awtload"
exports="$(for id in "${awt_ids[@]}"; do printf '\\t\\tJava_java_awt_%s_initIDs;\\n' "$id"; done)"
exports+='\t\tJava_java_awt_AWTEvent_nativeSetSource;\n\t\tJava_java_awt_Cursor_finalizeImpl;\n'
exports+='\t\tJava_sun_awt_SunToolkit_closeSplashScreen;'
sed -i "s#^\t\tJNI_OnLoad;\$#&\n$exports#" "$awtmap"
# A mark word (markOop) is an integer that HotSpot 8 keeps in a pointer and reads as
# `this`. Clang takes `this` as aligned and readable, so `value() & ~monitor_value` folds
# back to `this` and the read of a lock's displaced header moves before the check for a
# lock: an unlocked mark (0x1) is read as an address and the VM dies linking its first
# classes (ObjectSynchronizer::inflate). value() now hides where the number came from;
# OpenJDK 14 made the mark word a plain value for the same reason.
markoop="$src/hotspot/src/share/vm/oops/markOop.hpp"
[ "$(grep -c '^  uintptr_t value() const { return (uintptr_t) this; }$' "$markoop")" = 1 ] || {
  echo "markOop.hpp's value() has changed" >&2
  exit 1
}
sed -i 's#^  uintptr_t value() const { return (uintptr_t) this; }$#  // Our build (android/jre/8/build.sh): the compiler may not reason from `this`.\n  uintptr_t value() const { uintptr_t v = (uintptr_t) this; __asm__("" : "+r"(v)); return v; }#' "$markoop"
oslinux="$src/hotspot/src/os/linux/vm/os_linux.cpp"
[ "$(grep -c '^void os::init(void) {$' "$oslinux")" = 1 ] || {
  echo "os_linux.cpp's os::init has moved" >&2
  exit 1
}
sed -i 's#^void os::init(void) {$#\#ifdef __ANDROID__\n\#include <malloc.h>\n\#endif\n&\n\#ifdef __ANDROID__\n  // Our build (android/jre/8/build.sh): no heap pointer tags.\n  mallopt(M_BIONIC_SET_HEAP_TAGGING_LEVEL, M_HEAP_TAGGING_LEVEL_NONE);\n\#endif#' "$oslinux"
# The patch set finds clock_gettime through RTLD_DEFAULT, which is a null pointer on
# 64-bit Android, so HotSpot saw no monotonic clock and timed with the time of day
# (System.nanoTime jumps when the phone sets its clock). libc is opened by name instead.
[ "$(grep -c '^    handle = RTLD_DEFAULT;$' "$oslinux")" = 1 ] || {
  echo "os_linux.cpp's clock lookup has changed" >&2
  exit 1
}
sed -i 's#^    handle = RTLD_DEFAULT;$#    handle = dlopen("libc.so", RTLD_LAZY);#' "$oslinux"
# No serviceability agent (libsaproc and sa-jdi.jar, a debugger's parts the
# game never loads), whose copies of glibc's headers clash with the NDK's.
saproc="$src/hotspot/make/linux/makefiles/saproc.make"
defs="$src/hotspot/make/linux/makefiles/defs.make"
grep -q '^  BUILDLIBSAPROC = \$(LIBSAPROC)$' "$saproc" &&
  grep -q '^ADD_SA_BINARIES/aarch64 = ' "$defs" || {
  echo "the serviceability agent's build lines have moved" >&2
  exit 1
}
sed -i 's/^  BUILDLIBSAPROC = \$(LIBSAPROC)$/  BUILDLIBSAPROC =/' "$saproc"
sed -i '/^ADD_SA_BINARIES\/aarch64 = /,/[^\\]$/c ADD_SA_BINARIES/aarch64 =' "$defs"
sed -i 's/^      ADD_SA_BINARIES\/aarch64 += .*$//' "$defs"

# 2. A sysroot of the NDK's with the build machine's X11, fontconfig and CUPS headers,
# which OpenJDK's configure wants, and ALSA's, which OpenJDK 8's wants too (the patch set
# builds no ALSA library). Our copy, not the NDK's.
sysroot="$work/sysroot"
rm -rf "$sysroot"
cp -a "$toolchain/sysroot" "$sysroot"
inc="$sysroot/usr/include"
for dir in X11 fontconfig cups alsa; do
  [ -d "/usr/include/$dir" ] || {
    echo "::error::/usr/include/$dir is missing: install the build machine's headers" >&2
    exit 2
  }
  cp -a "/usr/include/$dir" "$inc/"
done

# Bionic has these in libc and clang its own builtins for libgcc: empty archives keep
# OpenJDK's link lines as they are. GCC's static libstdc++ and libsupc++ (HotSpot's and
# the font library's) are the NDK's libc++ and libc++abi, so no library of the runtime
# asks for a C++ library of the phone. Only the phone's compiler finds these (the
# wrapper below): OpenJDK 8 links HotSpot's own build tools with the same flags.
dummy="$work/dummy-libs"
rm -rf "$dummy"
mkdir -p "$dummy"
for lib in pthread rt thread_db gcc; do
  "$toolchain/bin/llvm-ar" cr "$dummy/lib$lib.a"
done
echo 'GROUP(-lc++_static -lc++abi)' > "$dummy/libstdc++.a"
# HotSpot asks only for libsupc++, yet uses operator new's std::nothrow, which the NDK
# keeps in libc++ itself: without it libjvm.so is left asking the phone for it.
echo 'GROUP(-lc++_static -lc++abi)' > "$dummy/libsupc++.a"
# OpenJDK takes the compiler for a GCC (its configure looks for "Free Software Foundation"
# in --version): a wrapper answers that and drops the flags only GCC knows. It says 5.5:
# 5 or newer for 8u492's aarch64 check, older than 6, whose flags (FLAGS_SETUP_GCC6_*)
# are GCC's own. HotSpot 8
# compares `this` with NULL in places, which clang would otherwise drop as undefined
# (what OpenJDK 8u adds for GCC 6 and newer: -fno-delete-null-pointer-checks).
bin="$work/bin"
mkdir -p "$bin"
for tool in clang clang++; do
  cat > "$bin/$target-$tool" <<EOF
#!/usr/bin/env bash
if [ "\${1:-}" = -dumpspecs ]; then exit 0; fi
if [ "\${1:-}" = --version ] || [ "\${1:-}" = -dumpversion ]; then
  [ "\$1" = -dumpversion ] && { echo 5.5; exit 0; }
  echo "$target-gcc (GCC) 5.5.0"
  echo "Copyright (C) 2015 Free Software Foundation, Inc."
  exit 0
fi
args=()
for arg in "\$@"; do
  case "\$arg" in
    -fno-var-tracking-assignments | -fno-lifetime-dse | -fcheck-new | -fpch-deps) ;;
    # GCC takes a C++ standard for C files too (HotSpot's libjsig), clang does not.
    -std=gnu++* | -std=c++*) [ "$tool" = clang++ ] && args+=("\$arg") ;;
    *) args+=("\$arg") ;;
  esac
done
exec "$toolchain/bin/${target}${api}-$tool" --sysroot="$sysroot" -L"$dummy" -Wno-unknown-warning-option \
  -Wno-unused-command-line-argument \
  -Wno-error -Wno-register -Wno-reserved-user-defined-literal -Wno-c++11-narrowing \
  -Wno-implicit-function-declaration -Wno-int-conversion -Wno-incompatible-pointer-types \
  -Wno-implicit-int -fcommon -fno-delete-null-pointer-checks -fno-strict-aliasing -Wl,--undefined-version "\${args[@]}"
EOF
  chmod +x "$bin/$target-$tool"
done
for tool in ar nm objcopy strip ranlib readelf; do
  ln -sf "$toolchain/bin/llvm-$tool" "$bin/$target-$tool"
done

# 3. FreeType for the phone, static and without the libraries it can use but OpenJDK
# does not need.
ft_archive="$work/freetype-$freetype_version.tar.xz"
if [ "$(sha256sum "$ft_archive" 2>/dev/null | cut -d' ' -f1)" != "$freetype_sha256" ]; then
  curl -sSfL --proto '=https' --proto-redir '=https' --retry 4 -o "$ft_archive" "$freetype_url"
fi
echo "$freetype_sha256  $ft_archive" | sha256sum -c --quiet
ft_src="$work/freetype-$freetype_version"
ft="$work/freetype"
rm -rf "$ft_src" "$ft"
tar -C "$work" -xJf "$ft_archive"
(
  cd "$ft_src"
  CC="$bin/$target-clang" AR="$toolchain/bin/llvm-ar" RANLIB="$toolchain/bin/llvm-ranlib" \
    CFLAGS="-O2 -fPIC" ./configure --host="$target" --prefix="$ft" \
    --enable-static --disable-shared --without-zlib --without-bzip2 --without-png \
    --without-harfbuzz --without-brotli > "$work/freetype-configure.log" 2>&1 || {
    tail -40 "$work/freetype-configure.log"
    exit 1
  }
  make -j"$(nproc)" > "$work/freetype-make.log" 2>&1 && make install >> "$work/freetype-make.log" 2>&1 || {
    tail -40 "$work/freetype-make.log"
    exit 1
  }
)
# OpenJDK 8 links libfontmanager with -lfreetype; it gets the static library through a
# linker script, so the runtime carries no libfreetype.so of its own.
rm -f "$ft/lib/libfreetype.la"
mv "$ft/lib/libfreetype.a" "$ft/lib/libfreetype_static.a"
echo "INPUT($ft/lib/libfreetype_static.a)" > "$ft/lib/libfreetype.so"

# 4. Configure and build the JRE image.
# Only the target compiler gets the sysroot (through the wrapper): OpenJDK 8 hands these
# flags to the build machine's compiler too, for HotSpot's own tools.
cflags="-O3 -DANDROID -D__ANDROID__=1 -DLE_STANDALONE"
# Android's linker reads only DT_RUNPATH ($ORIGIN included, from API 24) and ignores the
# older DT_RPATH.
ldflags="-Wl,--enable-new-dtags"
cd "$src"
PATH="$bin:$PATH" CC="$bin/$target-clang" CXX="$bin/$target-clang++" \
  bash ./configure \
  --openjdk-target="$target" \
  --with-boot-jdk="$BOOT_JDK" \
  --with-toolchain-type=gcc \
  --with-sysroot="$sysroot" \
  --with-extra-cflags="$cflags" \
  --with-extra-cxxflags="$cflags" \
  --with-extra-ldflags="$ldflags" \
  --with-jdk-variant=normal \
  --with-jvm-variants=server \
  --with-debug-level=release \
  --with-native-debug-symbols=none \
  --disable-zip-debug-info \
  --with-freetype-include="$ft/include/freetype2" \
  --with-freetype-lib="$ft/lib" \
  --with-cups-include="$inc" \
  --with-fontconfig-include="$inc" \
  --x-includes="$inc/X11" \
  --x-libraries=/usr/lib \
  --with-stdc++lib=static \
  --with-milestone=fcs \
  --with-update-version="$update" \
  --with-user-release-suffix=android \
  --with-vendor-name=launcher \
  --disable-precompiled-headers \
  --disable-ccache \
  AR="$toolchain/bin/llvm-ar" \
  NM="$toolchain/bin/llvm-nm" \
  OBJCOPY="$toolchain/bin/llvm-objcopy" \
  STRIP="$toolchain/bin/llvm-strip" \
  > "$work/configure-8.log" 2>&1 || {
  tail -60 "$work/configure-8.log"
  exit 1
}
build="$src/build/linux-aarch64-normal-server-release"
PATH="$bin:$PATH" make -C "$build" JOBS="$(nproc)" LOG=warn INCLUDE_SA=false images > "$work/make-8.log" 2>&1 || {
  grep -nE 'error:|Error [0-9]' "$work/make-8.log" | head -40
  tail -60 "$work/make-8.log"
  exit 1
}

# 5. The runtime the game needs: the JRE image without the tools a game never starts, the
# demos or the debugging agents, stripped.
jre="$work/jre-8"
rm -rf "$jre"
cp -a "$build/images/j2re-image" "$jre"
for tool in keytool orbd pack200 policytool rmid rmiregistry servertool tnameserv unpack200 jjs; do
  rm -f "$jre/bin/$tool"
done
rm -rf "$jre/man" "$jre/lib/aarch64/libattach.so" "$jre/lib/aarch64/libjdwp.so" \
  "$jre/lib/aarch64/libdt_socket.so"
find "$jre" -name '*.diz' -delete
# JRE_SYMBOLS=1 (the workflow's `symbols`, never published) keeps libjvm's symbols, so
# HotSpot's crash report on a phone names the functions it stopped in.
if [ "${JRE_SYMBOLS:-}" = 1 ]; then
  find "$jre" -name '*.so' ! -name libjvm.so -exec "$toolchain/bin/llvm-strip" --strip-unneeded {} +
  # Android's own crash report gives offsets only: the lab names them from this list.
  "$toolchain/bin/llvm-nm" -n -C --defined-only "$jre/lib/aarch64/server/libjvm.so" |
    grep -E '^[0-9a-f]+ [tTW] ' > "$jre/lib/aarch64/server/libjvm.map"
else
  find "$jre" -name '*.so' -exec "$toolchain/bin/llvm-strip" --strip-unneeded {} +
fi
"$toolchain/bin/llvm-strip" --strip-unneeded "$jre"/bin/* "$jre/lib/jexec" 2>/dev/null || true
[ -f "$jre/lib/aarch64/server/libjvm.so" ] || {
  echo "no lib/aarch64/server/libjvm.so in the image" >&2
  exit 1
}
# Every program and library finds its neighbours through DT_RUNPATH, never DT_RPATH, and
# only beside the runtime itself: a folder of the build machine or the phone in RUNPATH
# would let a library there stand in for ours.
stubs="$toolchain/sysroot/usr/lib/$target/$api"
unresolved=0
while IFS= read -r -d '' elf; do
  if ! head -c 4 "$elf" | grep -q 'ELF'; then continue; fi
  dynamic="$("$toolchain/bin/llvm-readelf" -d "$elf")"
  if grep -q '(RPATH)' <<< "$dynamic"; then
    echo "${elf#"$jre"/} has DT_RPATH, which Android ignores" >&2
    exit 1
  fi
  runpath="$(sed -n 's/.*(RUNPATH).*\[\(.*\)\]$/\1/p' <<< "$dynamic")"
  IFS=: read -r -a entries <<< "$runpath"
  for entry in "${entries[@]}"; do
    if [[ "$entry" != '$ORIGIN' && "$entry" != '$ORIGIN/'* ]]; then
      echo "${elf#"$jre"/} has a RUNPATH entry outside \$ORIGIN: $entry" >&2
      exit 1
    fi
  done
  # Every symbol it asks for must be in a library it names: Android's linker binds them all
  # at dlopen, where a desktop's binds lazily and never notices one nothing calls (HotSpot
  # built by clang left such template members out; so did the C++ library's std::nothrow).
  missing="$(LC_ALL=C comm -23 \
    <("$toolchain/bin/llvm-nm" -D --undefined-only "$elf" | awk '$1 == "U" {print $2}' |
      sed 's/@.*//' | LC_ALL=C sort -u) \
    <(sed -n 's/.*(NEEDED).*\[\(.*\)\]$/\1/p' <<< "$dynamic" | while read -r lib; do
      for dir in "$stubs" "$jre/lib/aarch64" "$jre/lib/aarch64/server" "$jre/lib/aarch64/jli"; do
        if [ -f "$dir/$lib" ]; then
          "$toolchain/bin/llvm-nm" -D --defined-only "$dir/$lib" | awk '{print $NF}' | sed 's/@.*//'
          break
        fi
      done
    done | LC_ALL=C sort -u))"
  # (Not the X11 and ALSA parts, which go below.)
  case "${elf##*/}" in libawt_xawt.so | libjsoundalsa.so | libsplashscreen.so) missing= ;; esac
  if [ -n "$missing" ]; then
    echo "${elf#"$jre"/} asks for symbols none of its libraries has:" >&2
    head -40 <<< "$missing" >&2
    unresolved=1
  fi
  # Nothing may ask for a library a phone does not have.
  while read -r needed; do
    case "$needed" in
      libc.so | libm.so | libdl.so | liblog.so | libandroid.so | libz.so) ;;
      libjvm.so | libjava.so | libjli.so | libverify.so | libnet.so | libnio.so | libawt.so) ;;
      libawt_headless.so | libfontmanager.so | libjava_crw_demo.so | libjsig.so | libzip.so) ;;
      libtinyiconv.so | libnpt.so | libmlib_image.so | libjsound.so | libmanagement.so) ;;
      libX11.so* | libXext.so* | libXi.so* | libXrender.so* | libXtst.so* | libasound.so*)
        # Only the X11 and ALSA parts a phone never loads may ask for these.
        case "${elf##*/}" in
          libawt_xawt.so | libjsoundalsa.so | libsplashscreen.so) ;;
          *) echo "${elf#"$jre"/} needs $needed" >&2; exit 1 ;;
        esac
        ;;
      *) echo "${elf#"$jre"/} needs $needed, which a phone lacks" >&2; exit 1 ;;
    esac
  done < <(sed -n 's/.*(NEEDED).*\[\(.*\)\]$/\1/p' <<< "$dynamic")
done < <(find "$jre/bin" "$jre/lib" -type f -print0)
[ "$unresolved" = 0 ] || exit 1
# The parts a phone never loads go: they would ask for X11 and ALSA.
rm -f "$jre/lib/aarch64/libawt_xawt.so" "$jre/lib/aarch64/libjsoundalsa.so" \
  "$jre/lib/aarch64/libsplashscreen.so"
if ! "$toolchain/bin/llvm-readelf" -d "$jre/bin/java" | grep -q '(RUNPATH).*\$ORIGIN'; then
  echo "bin/java has no DT_RUNPATH with \$ORIGIN: it would not find libjli.so" >&2
  exit 1
fi

# 5b. Caciocavallo (stage 5): AWT without a screen, so the versions before 1.6,
# which launchwrapper opens as an applet in a Frame, find a window to put it in. The game
# still draws through LWJGL on our surface: the LWJGL 2 layer only sizes the applet's
# canvas. Upstream's 1.9 release (2016), the last for Java 8: its shared peers and its
# headless toolkit (cacio-tta), pure Java, compiled here by the boot JDK. Not its JUnit
# runners, and nothing from PojavLauncher's fork, which adds Android natives and a
# prebuilt jar. GPL-2.0 with the Classpath Exception, as OpenJDK.
cacio_repo=https://github.com/CaciocavalloSilano/caciocavallo
cacio_commit=fbe46dd11bbe37e03c1ee56824e31a23b9a91e32 # the cacio-1.9 tag
cacio_tree=f8d5254c577cf490be55f8fe577505cd79f95106
cacio_sources=65
cacio="$work/caciocavallo"
if [ ! -d "$cacio/.git" ]; then
  git -c core.hooksPath=/dev/null init --quiet "$cacio"
fi
git -c core.hooksPath=/dev/null -C "$cacio" fetch --quiet --depth 1 "$cacio_repo" "$cacio_commit"
git -c core.hooksPath=/dev/null -C "$cacio" checkout --quiet --force FETCH_HEAD
# The commit is the one upstream's tag names; GitHub hands out any commit of its object
# store by name, so the tree is checked too: the content is bound whatever the name
# resolves to.
[ "$(git -c core.hooksPath=/dev/null -C "$cacio" rev-parse HEAD)" = "$cacio_commit" ] &&
  [ "$(git -c core.hooksPath=/dev/null -C "$cacio" rev-parse 'HEAD^{tree}')" = "$cacio_tree" ] || {
  echo "::error::Caciocavallo is not the pinned commit" >&2
  exit 1
}
git -c core.hooksPath=/dev/null -C "$cacio" clean --quiet -fdx
find "$cacio/cacio-shared/src/main/java" "$cacio/cacio-tta/src/main/java" -name '*.java' \
  ! -path '*/junit/*' | LC_ALL=C sort > "$work/cacio-sources"
[ "$(wc -l < "$work/cacio-sources")" = "$cacio_sources" ] || {
  echo "Caciocavallo's sources are not the $cacio_sources files reviewed" >&2
  exit 1
}
# Pure Java: no resources, nothing native.
if find "$cacio/cacio-shared/src/main" "$cacio/cacio-tta/src/main" -type f ! -name '*.java' |
  grep -q .; then
  echo "Caciocavallo carries files other than Java sources" >&2
  exit 1
fi
# Its toolkit picks the font manager that asks fontconfig, which a phone does not have.
# Ours is OpenJDK's X11FontManager, which reads the font configuration below when
# fontconfig answers nothing; it does not need X11 for that.
toolkit="$cacio/cacio-shared/src/main/java/sun/awt/peer/cacio/CacioToolkit.java"
fc_line='            System.setProperty("sun.font.fontmanager", "sun.awt.FcFontManager" /*"sun.awt.peer.cacio.CacioFontManager"*/);'
[ "$(grep -cxF "$fc_line" "$toolkit")" = 1 ] || {
  echo "Caciocavallo's font manager line has moved" >&2
  exit 1
}
sed -i 's|"sun.awt.FcFontManager" /\*"sun.awt.peer.cacio.CacioFontManager"\*/|"sun.awt.X11FontManager"|' "$toolkit"
grep -q '"sun.font.fontmanager", "sun.awt.X11FontManager");$' "$toolkit"
# A peer's dispose closes the Swing proxy window behind it, and Window.dispose waits for
# the event thread. AWT removes a peer while it holds the component tree's lock, which
# the event thread may be waiting for (a Swing revalidate): Quilt's applet launcher adds
# the applet twice, and 1.5.2 under Ornithe with Quilt's loader hung there on every lab
# phone (stage 10). Off the event thread the proxy closes on it afterwards instead.
peer="$cacio/cacio-shared/src/main/java/sun/awt/peer/cacio/CacioComponentPeer.java"
[ "$(grep -cxF '            proxy.dispose();' "$peer")" = 1 ] || {
  echo "Caciocavallo's proxy dispose line has moved" >&2
  exit 1
}
perl -0pi -e 's/            proxy\.dispose\(\);\n/            final ProxyWindow closing = proxy;\n            if (EventQueue.isDispatchThread()) {\n                closing.dispose();\n            } else {\n                EventQueue.invokeLater(new Runnable() {\n                    \@Override\n                    public void run() {\n                        closing.dispose();\n                    }\n                });\n            }\n/' "$peer"
[ "$(grep -c 'EventQueue.invokeLater(new Runnable() {' "$peer")" = 1 ]
classes="$work/cacio-classes"
rm -rf "$classes"
mkdir -p "$classes"
"$BOOT_JDK/bin/javac" -XDignore.symbol.file -nowarn -source 8 -target 8 -encoding UTF-8 \
  -d "$classes" @"$work/cacio-sources"
find "$classes" -exec touch -h -d '1980-01-01 00:00:00 UTC' {} +
rm -f "$jre/lib/cacio.jar"
(cd "$classes" && find . -type f | LC_ALL=C sort | zip -X -D -q "$jre/lib/cacio.jar" -@)
# The runtime that players download carries its licence and where it comes from.
mkdir -p "$jre/legal/caciocavallo"
cp "$cacio/LICENSE" "$jre/legal/caciocavallo/LICENSE"
cat > "$jre/legal/caciocavallo/README" <<EOF_CACIO
lib/cacio.jar is Caciocavallo, $cacio_repo at commit
$cacio_commit (tag cacio-1.9): the main sources of cacio-shared and cacio-tta,
GPL-2.0 with the Classpath Exception (LICENSE). Two changes: CacioToolkit sets
sun.font.fontmanager to sun.awt.X11FontManager instead of sun.awt.FcFontManager, and
CacioComponentPeer closes a peer's proxy window on the event thread without waiting for
it when the peer is disposed elsewhere.
EOF_CACIO
# Java's logical fonts on the phone's own: Roboto, Noto Serif and Droid Sans Mono, in
# /system/fonts on every Android from 8 on. One file for every style (Java draws bold and
# italic itself); no font goes into the runtime.
{
  echo "version=1"
  for logical in dialog:sans sansserif:sans serif:serif monospaced:mono dialoginput:mono; do
    for style in plain bold italic bolditalic; do
      echo "${logical%%:*}.$style.latin-1=Android ${logical#*:}"
    done
  done
  echo "sequence.allfonts=latin-1"
  echo "filename.Android_sans=/system/fonts/Roboto-Regular.ttf"
  echo "filename.Android_serif=/system/fonts/NotoSerif-Regular.ttf"
  echo "filename.Android_mono=/system/fonts/DroidSansMono.ttf"
} > "$jre/lib/fontconfig.properties"

# 6. Packed the same way every time: sorted, fixed time and owner, links as files.
name="jre-8-android-arm64.tar.xz"
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --dereference -C "$jre" -cf - . |
  xz -9e --threads=1 > "$out/$name"
(cd "$out" && sha256sum "$name" > "$name.sha256")
echo "$name: $(stat -c %s "$out/$name") bytes, sha256 $(cut -d' ' -f1 "$out/$name.sha256")"
