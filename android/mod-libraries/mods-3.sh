# shellcheck shell=bash disable=SC2154
# mods-3: Dear ImGui as imgui-java 1.86.11 has it (Veil 1.0.0, and with it Minecraft
# Backrooms Found Footage) and 1.90.0 with Assimp 5.2.2 (Cosmic Horizons 0.1.0), and two of our own that stand
# in for what a phone does not have: a computer's clipboard for pictures (Screencopy) and its
# Discord program (Phase's Discord Rich Presence).

imgui 1.86.11 2cef96d9936fdfcbedb3f9327d2463c6bf6f280e imgui \
  imgui=15b4a064f9244c430e65214f7249b615fb394321 \
  imnodes=e563371cee49eb42da08cca1e0209d30d452c665 \
  imgui-node-editor=d79ebdeb2375fa6c1f88a40e52e7d08c8d472b62 \
  imguizmo=f7bbbe39971d9d45816417a70e9b53a0f698c56e \
  implot=dea3387cdcc1d6a7ee3607f8a37a9dce8a85224f \
  imgui_club=d4cd9896e15a03e92702a578586c3f91bbde01e8 \
  ImGuiColorTextEdit=0a88824f7de8d0bd11d8419066caa7d3469395c4 \
  ImGuiFileDialog=007091af18c69a2eed15cf5016951eb481a1de79
imgui 1.90.0 c80552861d5de1c929dbe3210cba8b72792e4471 imgui \
  imgui=3369cbd2776d7567ac198b1a3017a4fa2d547cc3 \
  imnodes=8563e1655bd9bb1f249e6552cc6274d506ee788b \
  imgui-node-editor=b302971455b3719ec9b5fb94b2f92d27c62b9ff0 \
  imguizmo=bcdd86bb8a8019b373e46921c52ef7f2fdaa8b16 \
  implot=1f7a8c0314d838a76695bccebe0f66864f507bc0 \
  imgui_club=18f9feaab801bdde067d3401a83b3a1fcc4ff915 \
  imgui-knobs=4f207526f9ef036a0aff7edfaad92cfbe12d987a

# ----------------------------------------------------------------- Assimp (BSD-3-Clause)

# The commit LWJGL 3.3.1 names for its own. LWJGL finds ours by its plain name.
# Only OBJ and glTF are read: the mod loads no other models, and a resource pack can bring
# its own.
assimp="$work/assimp"
checkout "$assimp" a34688230d152345d04710e256224b71ce8ba8a1 https://github.com/assimp/assimp
(cmake -S "$assimp" -B "$work/assimp-build" -G Ninja --no-warn-unused-cli \
  -DCMAKE_TOOLCHAIN_FILE="$NDK_HOME/build/cmake/android.toolchain.cmake" \
  -DANDROID_STL=c++_static -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-26 \
  -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON -DCMAKE_BUILD_TYPE=Release \
  -DASSIMP_BUILD_ALL_IMPORTERS_BY_DEFAULT=OFF -DASSIMP_BUILD_ALL_EXPORTERS_BY_DEFAULT=OFF \
  -DASSIMP_BUILD_OBJ_IMPORTER=ON -DASSIMP_BUILD_GLTF_IMPORTER=ON \
  -DASSIMP_BUILD_ZLIB=ON -DASSIMP_BUILD_ASSIMP_TOOLS=OFF -DASSIMP_BUILD_TESTS=OFF \
  -DASSIMP_INSTALL=OFF -DASSIMP_WARNINGS_AS_ERRORS=OFF \
  -DCMAKE_C_FLAGS="${flags[*]}" -DCMAKE_CXX_FLAGS="${flags[*]} -w" \
  -DCMAKE_SHARED_LINKER_FLAGS="${link[*]:1}" &&
  ninja -C "$work/assimp-build" assimp) > "$work/assimp.log" 2>&1 ||
  { tail -30 "$work/assimp.log" >&2; exit 1; }
"$bin/llvm-strip" -o "$out/libassimp.so" "$work/assimp-build/bin/libassimp.so"
notices libassimp.so "$assimp/LICENSE"

# ------------------------------------------------------------------------------ our own

"${cc[@]}" -O2 -Wall -Werror -o "$out/libarboard-java-1.1.3.so" "$here/arboard.c"
"${cc[@]}" -O2 -Wall -Werror -o "$out/libdiscord-rpc.so" "$here/discord-rpc.c"

functions libimgui-1.86.11-java64.so Java_imgui_ 2142
functions libimgui-1.90.0-java64.so Java_imgui_ 3883
functions libassimp.so ai 127
functions libarboard-java-1.1.3.so Java_io_github_imurx_arboard_ 9
functions libdiscord-rpc.so Discord_ 10
