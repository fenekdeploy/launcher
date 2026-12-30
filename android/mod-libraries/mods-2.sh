# shellcheck shell=bash disable=SC2154
# mods-2: the libraries of Axiom 5.4.1 to 6.2.1 (Dear ImGui 1.92, zstd-jni), Flashback 0.43.3
# to 0.50.0 (Dear ImGui 1.90) and Physics Mod 3.0.33 to 3.2.8 (PhysX).

zstd 1.6.0-1 b753d79b75a3e4825dbce8e1636afdfc1508967f \
  ac44fde1f06dffe0cfe64f9ccc4fc9479a1441d0b99ea600d84cd160d9358068
zstd 1.5.7-6 c3cf9086c1b27cad79ffb34dadd9e505feba51c0 \
  6907c1f8b606aeda28ff7497707884594c25387ad359072fc00dd09f93e7015b

imgui moulberry92 4a2813430cc2bc64ba2106289d0c8606e656f32d imgui/moulberry92 \
  imgui=b1bcb12a624af7509894c8e77dd47416997777fa \
  imnodes=b2ec254ce576ac3d42dfb7aef61deadbff8e7211 \
  imgui-node-editor=021aa0ea4da13fed864bafb2a92d4c5205076866 \
  imguizmo=a15acd87a3f3241a29ea1363ceafc680dca3a96b \
  implot=524f9fcd48d76c13fdf94c5ffbba8787a1ff7e39 \
  imgui_club=a7eab6ccb9fec09f37705406a06bb3bfc09597fe \
  imgui-knobs=8a43bf7b31c4166ec50f3a52c382c2cc66a91516 \
  ImGuiColorTextEdit=e8c57994dddfb533391b3bcc02be1b7596404297
imgui moulberry90 c80552861d5de1c929dbe3210cba8b72792e4471 imgui/moulberry90 \
  imgui=3369cbd2776d7567ac198b1a3017a4fa2d547cc3 \
  imnodes=8563e1655bd9bb1f249e6552cc6274d506ee788b \
  imgui-node-editor=b302971455b3719ec9b5fb94b2f92d27c62b9ff0 \
  imguizmo=bcdd86bb8a8019b373e46921c52ef7f2fdaa8b16 \
  implot=1f7a8c0314d838a76695bccebe0f66864f507bc0 \
  imgui_club=18f9feaab801bdde067d3401a83b3a1fcc4ff915 \
  imgui-knobs=4f207526f9ef036a0aff7edfaad92cfbe12d987a

# ------------------------------------------------ physx-jni (MIT), PhysX (BSD-3-Clause)

# Physics Mod's author's own, with more functions than the project's 2.5.1.
bindings=3f02dc73dd73a5956fe00d1ad10055ec95de6dd3
engine=6c81bfef4f027be4b05a309b9d6f26ac84873788
fetch physx-jni.tar.gz 96590761b555c2e520d39f0637e7d290514c2cadfa1d934686e3aba7d131074f "https://codeload.github.com/haubna/physx-jni/tar.gz/$bindings"
fetch physx.tar.gz 743bd81ad294688d06c252e919f64eec8d5d61e2e6755d64857c56e07fb438e8 "https://codeload.github.com/haubna/PhysX/tar.gz/$engine"
tar -xzf "$work/physx-jni.tar.gz" -C "$work"
tar -xzf "$work/physx.tar.gz" -C "$work"
physx libphysxjnibindings_64-2.5.1-physicsmod.so "$work/PhysX-$engine/physx" \
  "$work/physx-jni-$bindings" 0.9.0 android "$work/physx-jni-$bindings/NOTICE.md"

functions libzstd-jni-1.6.0-1.so Java_com_github_luben_zstd_ 153
functions libzstd-jni-1.5.7-6.so Java_com_github_luben_zstd_ 148
functions libimgui-moulberry92-java64.so Java_imgui_moulberry92_ 4000
functions libimgui-moulberry90-java64.so Java_imgui_moulberry90_ 3883
# Without the graphics card's part (CUDA) of the mod's own, which Android has none for.
functions libphysxjnibindings_64-2.5.1-physicsmod.so Java_physx_ 4435
