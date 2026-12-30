# shellcheck shell=bash disable=SC2154
# mods-8: Burningwave's JVM driver (MIT) in The Impossible Library, and Lua with JNLua and
# Eris (MIT) in OpenComputers from 1.8.0 on.

# The Impossible Library 0.4.0 to 0.4.4 has jvm-driver 8.14, whose field functions differ,
# and from 0.4.5 on 8.19.
driver() { # <version> <commit> <sha256>
  local src="$work/jvm-driver-$2/native/src/main/c-c++/org/burningwave/jvm" name="libnativeexecutor-$1.so"
  fetch "driver-$1.tar.gz" "$3" "https://codeload.github.com/burningwave/jvm-driver/tar.gz/$2"
  tar -xzf "$work/driver-$1.tar.gz" -C "$work"
  "$bin/aarch64-linux-android26-clang++" "${flags[@]}" "${link[@]}" -O2 -fvisibility=hidden \
    -static-libstdc++ -o "$out/$name" "$src/NativeEnvironment.cpp" "$src/NativeExecutor.cpp"
  notices "$name" "$work/jvm-driver-$2/LICENSE"
}
driver 8.14 cdf9c68173734c2303a758a7aa2e1b92cc618dc3 \
  3f18d24625c85d16da80e76a407727688437af002247e84acbf9df7cb708933a
driver 8.19 6afa603a8749f7d77138e2e8c3d098731c6ac935 \
  8fa3141df7d09915eb8fa13781581ee7799add42392c779f49fcdc616f2d8498

# As the project's own native/meson.build: Lua without its files and its loading of
# libraries, which a computer in the game must not have.
jnlua=c6b793f6f6426d7f20aa408c675704ee7371cb8d
fetch jnlua.tar.gz 0cfb0a268d4cb116fe79e021e80ae1bc87b2aa4abe92db2ce8481c265a0bb6bf \
  "https://codeload.github.com/MightyPirates/OC-JNLua/tar.gz/$jnlua"
tar -xzf "$work/jnlua.tar.gz" -C "$work"
lua() { # <version without its dot> <commit> <sha256>
  local files src="$work/OC-Eris-$2" own="$work/OC-JNLua-$jnlua"
  fetch "lua$1.tar.gz" "$3" "https://codeload.github.com/MightyPirates/OC-Eris/tar.gz/$2"
  tar -xzf "$work/lua$1.tar.gz" -C "$work"
  mapfile -t files < <(find "$src/src" -name '*.c' ! -name lua.c ! -name luac.c \
    ! -name linit.c ! -name liolib.c ! -name loadlib.c | LC_ALL=C sort)
  "${cc[@]}" -O3 -w -Wno-error=int-conversion -fno-strict-aliasing -D_REENTRANT -DLUA_USE_LINUX -DNDEBUG \
    -I"$src/src" -I"$own/native/src" -o "$out/libjnlua$1.so" "${files[@]}" \
    "$own"/native/src/{jnlua,liolib_none,loadlib_none}.c -lm
  notices "libjnlua$1.so" "$own/LICENSE" "$src/LICENSE"
}
lua 52 8521ba47320e4d5c29beea1f4aec4ce9f530be72 9d2a7dec1178662447ebd152b4b36754184f631216d416fdc4e27fdac3eeed71
lua 53 6c63fee85b1b42b32143541fefdb31c015d9e894 ab6e0012cfaf87750faaedab5ce82609f6380c1617f34abebcbe21645447c243
lua 54 54ad82f14844ff6da63569ab183902d5cb464447 499eebef231c9d0c8397f126f8a6ea7b6bf9d4ef3f24b2c6332cee7ec12c7e27

functions libnativeexecutor-8.14.so Java_org_burningwave_jvm_ 39
functions libnativeexecutor-8.19.so Java_org_burningwave_jvm_ 40
functions libjnlua52.so Java_li_cil_repack_com_naef_jnlua_ 87
functions libjnlua53.so Java_li_cil_repack_com_naef_jnlua_ 88
functions libjnlua54.so Java_li_cil_repack_com_naef_jnlua_ 88
