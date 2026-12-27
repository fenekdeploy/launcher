#!/usr/bin/env bash
# Runs a command of the Debian 12 package build (the development repository's Package
# workflow on a ci-linux runner, the public repository's Build workflow on GitHub's) in
# the image of the Dockerfile beside it, in the checkout:
#   build/debian12/run.sh <command> [<argument>...]
# The image is built when this machine does not have it yet; Docker keeps it for the
# next builds. The command runs as the runner's user (its files stay the runner's), with
# the checkout and the build folder (.github/rust-target.sh debian12) at their own paths,
# and a home in the runner's work folder that keeps Cargo's downloads, npm's cache and
# Tauri's bundling tools between builds. It runs below normal priority, like the builds
# on the runner itself (.github/nice-rustc.sh).
set -euo pipefail
(( $# > 0 )) || { echo "::error::run.sh <command> [<argument>...]"; exit 2; }
: "${CARGO_TARGET_DIR:?set it to the Rust build folder (.github/rust-target.sh debian12 on our runners)}"

toolchain=$(sed -n 's/^channel *= *"\([0-9.]*\)"$/\1/p' rust-toolchain.toml)
node=$(tr -d '[:space:]' < .nvmrc)
[[ "$toolchain" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$node" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
  { echo "::error::rust-toolchain.toml and .nvmrc name exact versions"; exit 2; }
tag=$({ cat build/debian12/Dockerfile; echo "$toolchain $node"; } | sha256sum | cut -c1-16)
image="launcher-debian12:$tag"

if ! docker image inspect "$image" > /dev/null 2>&1; then
  echo "Building the image (Rust $toolchain, Node $node)"
  docker build --pull -t "$image" --build-arg "RUST_TOOLCHAIN=$toolchain" \
    --build-arg "NODE_VERSION=$node" build/debian12
  # Images of earlier toolchains or Node.
  docker image ls launcher-debian12 --format '{{.Repository}}:{{.Tag}}' | grep -vxF "$image" |
    xargs -r docker image rm > /dev/null 2>&1 || true
fi

# Our runners keep it in RUNNER_KEEP (.github/rust-target.sh); a fresh machine in its
# temporary folder.
home="${RUNNER_KEEP:-${RUNNER_TEMP:?run it in a GitHub Actions job}}/.home-debian12"
mkdir -p "$home"
# One container per runner: a cancelled job's is stopped here and by the next job.
runner="${RUNNER_NAME:-local}"
name="debian12-${runner//[^A-Za-z0-9_.-]/-}"
docker rm -f "$name" > /dev/null 2>&1 || true
trap 'docker rm -f "$name" > /dev/null 2>&1 || true' EXIT INT TERM

# APPIMAGE_EXTRACT_AND_RUN: linuxdeploy is itself an AppImage; containers have no FUSE.
# LDAI_RUNTIME_FILE: the AppImage runtime build/appimage-tools.sh put beside the
# bundler's tools (in <home>/.cache/tauri), so linuxdeploy's appimage plugin does not
# download it from GitHub.
# NODE_OPTIONS: the interface's build needs over 2 GB, Node's own limit on a machine with
# 16 GB of memory, where it ended with "JavaScript heap out of memory".
arch="$(uname -m)"
docker run --rm --name "$name" --init -u "$(id -u):$(id -g)" \
  -v "$PWD:$PWD" -w "$PWD" -v "$CARGO_TARGET_DIR:$CARGO_TARGET_DIR" -v "$home:/home/build" \
  -e HOME=/home/build -e CARGO_HOME=/home/build/.cargo -e APPIMAGE_EXTRACT_AND_RUN=1 \
  -e "LDAI_RUNTIME_FILE=/home/build/.cache/tauri/runtime-$arch" \
  -e NODE_OPTIONS=--max-old-space-size=4096 \
  -e CI -e GITHUB_ACTIONS -e GITHUB_SHA -e CARGO_TARGET_DIR -e CARGO_TERM_COLOR \
  -e CARGO_INCREMENTAL -e CARGO_PROFILE_RELEASE_LTO -e CARGO_PROFILE_RELEASE_CODEGEN_UNITS \
  -e LAUNCHER_MSA_CLIENT_ID -e LAUNCHER_UPDATE_PUBKEY -e LAUNCHER_DISCORD_APP_ID \
  -e LAUNCHER_GOOGLE_CLIENT_ID -e LAUNCHER_GOOGLE_CLIENT_SECRET \
  -e CARGO_PROFILE_RELEASE_DEBUG -e CARGO_PROFILE_RELEASE_STRIP -e LAUNCHER_BUILD \
  -e LAUNCHER_SYMBOLS -e LAUNCHER_SYMBOLS_FROM \
  "$image" nice -n 10 "$@"
