# shellcheck shell=bash disable=SC2154
# mods-9: PhysX for older versions of Physics Mod: 3.0.8 to 3.0.20 (Minecraft 1.20 to
# 1.20.4) has physx-jni 2.2.2, and 3.0.14 to 3.0.32 (1.20.5 to 1.21.5) has 2.3.2, both the
# project's own. Without the graphics card's part (CUDA), like mods-2.

sources() { # <physx-jni's commit> <sha256> <PhysX's commit> <sha256>
  fetch "physx-jni-$1.tar.gz" "$2" "https://codeload.github.com/fabmax/physx-jni/tar.gz/$1"
  tar -xzf "$work/physx-jni-$1.tar.gz" -C "$work" --exclude='*.so' --exclude='*.dll' --exclude='*.dylib'
  fetch "PhysX-$3.tar.gz" "$4" "https://codeload.github.com/fabmax/PhysX/tar.gz/$3"
  tar -xzf "$work/PhysX-$3.tar.gz" -C "$work" "PhysX-$3/physx"
}

jni=ff8c09235300f2fdb294d5d19588299ac894db2a
engine=456dc06d7ef0413d5dd84beff9e2b6877b980648
sources "$jni" af61789be4fac78b6cbf0e3302957469c30dbfd6100a4e3a14e3aa6b9a6d8b92 \
  "$engine" 5767c8338742980abe12c032a6e1b854ed93fea17972eced29918f6e307bdbc2
physx libphysxjnibindings_64-2.3.2.so "$work/PhysX-$engine/physx" \
  "$work/physx-jni-$jni" 0.9.0 android "$work/physx-jni-$jni/NOTICE.md"

# 2.2.2 came before the project built for Android: its commit that began to is put on top.
# Its generator knows no Android either; a Mac's bindings are the ones without CUDA.
jni=b7fc53454c3c0dde5a2812bad42a9b65aa2beb49
engine=4817ac48c6f819fc576928e04d03b20694858b69
android=195aedf686c519ce69e112bf3877421aa0b57456
sources "$jni" 7d58fb1ab5ceadaf77018281d138ef131408ed39659040b05b07860f8fbe7714 \
  "$engine" c8b46238df0c38a73e871333f138279a4b2009cfa0a26f80ddc12bdb793a9caf
git init -q "$work/android"
git -C "$work/android" fetch -q --depth 2 https://github.com/fabmax/PhysX "$android"
git -C "$work/android" diff "$android~" "$android" -- physx/include physx/source \
  ':!*/PhysXJniGlue.h' > "$work/android.patch"
patch -s -p1 -d "$work/PhysX-$engine" < "$work/android.patch"
physx libphysxjnibindings_64-2.2.2.so "$work/PhysX-$engine/physx" \
  "$work/physx-jni-$jni" 0.8.2 macos "$work/physx-jni-$jni/NOTICE.md"

functions libphysxjnibindings_64-2.3.2.so Java_physx_ 4349
functions libphysxjnibindings_64-2.2.2.so Java_physx_ 4032
