# shellcheck shell=bash disable=SC2154
# mods-10: PhysX 4.1 (BSD-3-Clause) with physx-jni (MIT) for the oldest versions of Physics
# Mod: 2.9.2 to 2.12.5 (Minecraft 1.18.2 to 1.19.4) has physx-jni 1.1.0, and 2.6.9 (1.16.5
# and 1.17.1) has 0.4.15. The two differ in what they call in Java, so each has its own.

# PhysX 4.1 builds for Android by itself; the C++ between it and Java is in its sources too,
# but only the computers' builds have a target for it.
physx4() { # <version> <physx-jni's commit> <sha256> <PhysX's commit> <sha256>
  local dir include=() tree="$work/PhysX4-$4" name="libphysxjnibindings_64-$1.so"
  local src="$tree/physx/source"
  fetch "physx-jni-$1.tar.gz" "$3" "https://codeload.github.com/fabmax/physx-jni/tar.gz/$2"
  tar -xzf "$work/physx-jni-$1.tar.gz" -C "$work" "physx-jni-$2/LICENSE" "physx-jni-$2/NOTICE.md"
  fetch "PhysX4-$1.tar.gz" "$5" "https://codeload.github.com/fabmax/PhysX4/tar.gz/$4"
  tar -xzf "$work/PhysX4-$1.tar.gz" -C "$work" \
    "PhysX4-$4"/{physx/{compiler,include,source},pxshared,externals/cmakemodules}

  # Today's compiler has more warnings, and takes no lane number past a register's end even
  # in a branch that never runs: the sources have a way without it for another system.
  sed -i 's/-Werror //' "$src/compiler/cmake/android/CMakeLists.txt"
  sed -i '/^PX_FORCE_INLINE Vec4V V4SplatElement/,/^}/s/^#if PX_UWP/#if 1/' \
    "$src/foundation/include/unix/neon/PsUnixNeonInlineAoS.h"
  # The graphics card's part (CUDA) answers "none", as on a Mac.
  sed -i 's/defined(__APPLE__)/defined(__ANDROID__)/' "$src/physxwebbindings/src/PhysXJs.h"
  # Android's JNI takes the thread's place for its environment under its own type.
  sed -i 's/((void\*\*) &env/(\&env/' "$src/physxjnibindings/src/glue.h"

  rm -rf "$work/physx4"
  (PM_CMakeModules_PATH="$tree/externals/cmakemodules" PM_PxShared_PATH="$tree/pxshared" \
    cmake -S "$tree/physx/compiler/public" -B "$work/physx4" -G Ninja --no-warn-unused-cli \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
    -DCMAKE_TOOLCHAIN_FILE="$NDK_HOME/build/cmake/android.toolchain.cmake" \
    -DANDROID_STL=c++_static -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-26 \
    -DCMAKE_BUILD_TYPE=release -DTARGET_BUILD_PLATFORM=android \
    -DPHYSX_ROOT_DIR="$tree/physx" -DPXSHARED_PATH="$tree/pxshared" \
    -DPXSHARED_INSTALL_PREFIX="$work/physx4/pxshared" -DCMAKEMODULES_VERSION=1 \
    -DCMAKEMODULES_PATH="$tree/externals/cmakemodules" \
    -DPX_OUTPUT_LIB_DIR="$work/physx4" -DPX_OUTPUT_BIN_DIR="$work/physx4" \
    -DPX_GENERATE_STATIC_LIBRARIES=TRUE -DCMAKE_INSTALL_PREFIX="$work/physx4/install" \
    -DCMAKE_CXX_FLAGS="-w ${flags[*]}" &&
    ninja -C "$work/physx4") > "$work/physx4.log" 2>&1 ||
    { tail -30 "$work/physx4.log" >&2; exit 1; }

  for dir in foundation/include common/include common/src physxvehicle/src \
    physxvehicle/src/physxmetadata/include physxmetadata/extensions/include \
    physxmetadata/core/include physxextensions/src/serialization/Xml pvdsdk/src pvd/include; do
    include+=(-I"$src/$dir")
  done
  "$bin/aarch64-linux-android26-clang++" "${flags[@]}" "${link[@]}" -w -O3 -std=c++11 \
    -fno-exceptions -fno-rtti -ffunction-sections -fdata-sections -Wl,--gc-sections \
    -DNDEBUG -DPX_SUPPORT_PVD=0 -DPX_PHYSX_STATIC_LIB \
    -I"$tree/physx/include" -I"$tree/pxshared/include" "${include[@]}" \
    -static-libstdc++ -o "$out/$name" "$src/physxjnibindings/src/PhysXJni.cpp" \
    -Wl,--start-group "$work"/physx4/bin/*/release/*.a -Wl,--end-group -llog
  notices "$name" "$work/physx-jni-$2/LICENSE" "$work/physx-jni-$2/NOTICE.md"
}
physx4 1.1.0 be9bfcd306200155ecdcbffc76a985ae583e624c \
  85fd71eecf58dd9aa93a243863b454636c58c228c73af0b085e7d543eb729d88 \
  5951e9dbe1e4d003bb7524cfa6aeca19356dc838 \
  d3a9a7f3395756799f6a51a96c13977dc6f20274796bd2cd80f993fd4f706b4c
physx4 0.4.15 f9e61702d6c265b55a600ff5eedfbcdf36925309 \
  39c028d81e18c75a24074b6674fa35e68b56685e9440d92c2b25cca26058d67e \
  f05e987d67bd0447d4f6c925b40a512e950098a5 \
  1602e89b0deb230a122bd78686cc09b3f3edf8d4eb6e9ddc0702381997b5062f

functions libphysxjnibindings_64-1.1.0.so Java_physx_ 2936
functions libphysxjnibindings_64-0.4.15.so Java_physx_ 2824
