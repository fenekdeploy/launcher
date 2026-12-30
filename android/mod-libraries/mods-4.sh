# shellcheck shell=bash disable=SC2154
# mods-4: SDL 2's gamepads for Controllable (not built here any more), the physics of Sable
# (and with it of Create Aeronautics), xxHash as LWJGL 3.3.3 has it (GPUTape), Dear ImGui as imgui-java
# 1.88.0 (Veil in Sable 1, SDM Core) and 1.89.0 (SDM UI Library) have it, zstd-jni 1.5.7-1
# (DashLoader).

# Its libsdl2.so was built of our sdl2.c as of commit 8fafd0a0. mods-11.sh has the one since.

zstd 1.5.7-1 6a6b1b10326557a136cbd0c71c8447d5b8c763a6 \
  a38a4716b89e37a389d759bcdbe93fa88c95ec048d40f3f564a05711728b5602

imgui 1.88.0 2a605f0d8500f27e13fa1d2b4cf8cadd822789f4 imgui \
  imgui=9cd9c2eff99877a3f10a7f9c2a3a5b9c15ea36c6 \
  imnodes=8563e1655bd9bb1f249e6552cc6274d506ee788b \
  imgui-node-editor=d79ebdeb2375fa6c1f88a40e52e7d08c8d472b62 \
  imguizmo=e2bc419c8826a3d632d3974aab201b0fee770263 \
  implot=116024321845529bd9aacaa00216d91f15b430e2 \
  imgui_club=d4cd9896e15a03e92702a578586c3f91bbde01e8 \
  imgui-knobs=4f207526f9ef036a0aff7edfaad92cfbe12d987a \
  ImGuiColorTextEdit=0a88824f7de8d0bd11d8419066caa7d3469395c4 \
  ImGuiFileDialog=007091af18c69a2eed15cf5016951eb481a1de79
# Its author's build leaves the text editor and the file dialog out.
imgui 1.89.0 35fc78dbd97c80ce8e867693c57690837cbf50d0 imgui \
  imgui=1d8e48c161370c37628c4f37f3f87cb19fbcb723 \
  imnodes=8563e1655bd9bb1f249e6552cc6274d506ee788b \
  imgui-node-editor=b302971455b3719ec9b5fb94b2f92d27c62b9ff0 \
  imguizmo=ba662b119d64f9ab700bb2cd7b2781f9044f5565 \
  implot=18c72431f8265e2b0b5378a3a73d8a883b2175ff \
  imgui_club=d4cd9896e15a03e92702a578586c3f91bbde01e8 \
  imgui-knobs=4f207526f9ef036a0aff7edfaad92cfbe12d987a

# ----------------------------------------- LWJGL (BSD-3-Clause), xxHash (BSD-2-Clause)

# LWJGL finds ours by its plain name: the mod brings none for ARM.
fetch lwjgl.tar.gz 54c4948e1cf8b765cd5d6db2a2a852a6f747c41ca509453befcbceac13073818 \
  https://codeload.github.com/LWJGL/lwjgl3/tar.gz/4546b9836c4238c0305a7a64646f31a3bc007e14
mkdir "$work/lwjgl"
tar -xzf "$work/lwjgl.tar.gz" -C "$work/lwjgl" --strip-components=1 --wildcards \
  '*/LICENSE.md' '*/modules/lwjgl/core/src/main/c/*' '*/modules/lwjgl/xxhash/src/*'
c="$work/lwjgl/modules/lwjgl"
"${cc[@]}" -std=c11 -O3 -w -DNDEBUG -DLWJGL_LINUX -DLWJGL_arm64 -D_GNU_SOURCE \
  -I"$c/core/src/main/c" -I"$c/core/src/main/c/linux" -I"$c/xxhash/src/main/c" \
  -o "$out/liblwjgl_xxhash.so" "$c"/xxhash/src/generated/c/*.c "$c/xxhash/src/main/c/xxhash.c"
sed -n '/^ \*/p;/^ \*\//q' "$c/xxhash/src/main/c/xxhash.h" > "$work/xxhash-LICENSE"
notices liblwjgl_xxhash.so "$work/lwjgl/LICENSE.md" "$work/xxhash-LICENSE"

# ----------------- Sable (PolyForm Shield 1.0.0), Rapier (Apache-2.0) and their crates

# The author's own build (sable_rapier/build.gradle) for one system more: the same nightly
# Rust, the versions of the lock file. The sum below tells that this day's nightly is still the
# one we reviewed; rustup then fetches a copy of its own and checks it by its own sums.
rust=nightly-2026-01-29
fetch rust.toml 38ee68e2c21cc717cce6e2e7e0a3d7666b91c7d204463014c57da9a7581ebb25 \
  "https://static.rust-lang.org/dist/${rust#nightly-}/channel-rust-nightly.toml"
export CARGO_HOME="$work/cargo" RUSTUP_HOME="$work/rustup" RUSTUP_TOOLCHAIN="$rust"
mkdir -p "$CARGO_HOME" "$RUSTUP_HOME"
rustup toolchain install "$rust" --profile minimal -t aarch64-linux-android --no-self-update \
  > "$work/rustup.log" 2>&1 || { tail -20 "$work/rustup.log" >&2; exit 1; }

sable() { # <the first version that has it> <commit> <the Rust sources' path> [alone: no workspace]
  local src="$work/sable" name="libsable_rapier-$1.so" crates
  rm -rf "$src"
  git init -q "$src"
  git -C "$src" remote add origin https://github.com/ryanhcode/sable
  git -C "$src" fetch -q --depth 1 --filter=blob:none origin "$2"
  git -C "$src" -c advice.detachedHead=false checkout -q "$2" -- LICENSE.md "$3"
  [ "$(git -C "$src" rev-parse FETCH_HEAD)" = "$2" ]
  # One place for every version, so that the crates they share are built once.
  rm -rf "$work/rapier"
  mv "$src/$3" "$work/rapier"
  # Before 1.0.6 its two crates stood apart, and cargo then puts the whole path of the one
  # into the names of the other, so that another folder gives another file. A workspace over
  # both, as the author made one later, does not.
  if [ "${4:-}" = alone ]; then
    mv "$work/rapier/rapier/Cargo.lock" "$work/rapier/"
    printf '%s\n' '[workspace]' 'resolver = "2"' 'members = ["rapier", "marten"]' \
      '[profile.release]' 'codegen-units = 1' > "$work/rapier/Cargo.toml"
  fi
  (cd "$work/rapier" &&
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$bin/aarch64-linux-android26-clang" \
      RUSTFLAGS="--remap-path-prefix=$work=. -C strip=symbols ${link[*]/#/-C link-arg=}" \
      cargo build --release --locked --lib -p sable_rapier --target aarch64-linux-android \
      --target-dir "$work/rapier-build") > "$work/sable.log" 2>&1 ||
    { tail -30 "$work/sable.log" >&2; exit 1; }
  cp "$work/rapier-build/aarch64-linux-android/release/libsable_rapier.so" "$out/$name"
  crates=$(cd "$work/rapier" && cargo metadata --locked --format-version 1 \
    --filter-platform aarch64-linux-android 2> /dev/null |
    grep -oE '"manifest_path":"[^"]*"' | cut -d'"' -f4 | grep "/cargo/" | xargs -n1 dirname)
  mapfile -t notes < <(find $crates "$CARGO_HOME"/git/checkouts/rapier-*/* -maxdepth 1 -type f \
    \( -iname 'LICENSE*' -o -iname 'COPYING*' \) | LC_ALL=C sort -u)
  notices "$name" "$src/LICENSE.md" "${notes[@]}"
}
sable 1.0.4 697394921d82ab3104b3b00700b46b9070e15f14 common/src/main/rust alone
sable 1.0.6 988a28822cd60a3784f01b0b5f44baa4f2c1e1e1 common/src/main/rust
sable 1.1.0 78b41b6d4c621dddb2fb40000220951b703e8651 common/src/main/rust
sable 1.2.0 f68bc49a9b715d4e41dbd60118f59b5f1df9cb49 common/src/main/rust
sable 2.0.0 17d29f5b99d50e3cc13b536b23f9181ade99f14f sable_rapier/src/main/rust
sable 2.0.4 b3ce94b20b614822a255e13ee44aff9ff39cb699 sable_rapier/src/main/rust

functions libzstd-jni-1.5.7-1.so Java_com_github_luben_zstd_ 144
functions libimgui-1.88.0-java64.so Java_imgui_ 3910
functions libimgui-1.89.0-java64.so Java_imgui_ 3864
functions liblwjgl_xxhash.so Java_org_lwjgl_ 50
functions libsable_rapier-1.0.4.so Java_dev_ryanhcode_sable_ 48
functions libsable_rapier-1.0.6.so Java_dev_ryanhcode_sable_ 48
functions libsable_rapier-1.1.0.so Java_dev_ryanhcode_sable_ 50
functions libsable_rapier-1.2.0.so Java_dev_ryanhcode_sable_ 50
functions libsable_rapier-2.0.0.so Java_dev_ryanhcode_sable_ 53
functions libsable_rapier-2.0.4.so Java_dev_ryanhcode_sable_ 53
