#!/usr/bin/env bash
# Builds the launcher's Flatpak from source into an unsigned OSTree repository in <out>
# (a tar and the commit's id), for our own Flatpak repository on upd.lapi.sh (not
# Flathub). Run it from the repository's root with flatpak, flatpak-builder, ostree,
# appstreamcli, the pinned Node and `npm ci` done:
#   build/flatpak/build.sh <out>
# The runtime and SDK extensions are installed from Flathub at the commits in
# build/flatpak/runtimes.txt and refused at any other. The sources are this tree's files
# (git's list) with the crates vendored and node_modules copied in before the sandbox, so
# flatpak-builder builds with no network. The release settings (LAUNCHER_* of
# build/settings.sh) go into the build's environment, which is otherwise the sandbox's
# own. Nothing here is signed: the update service signs the commit it has checked
#
set -euo pipefail

out="${1:?usage: build/flatpak/build.sh <out>}"
root="$(pwd)"
here="$root/build/flatpak"
app_id="to.fenek.launcher"
[ "$(uname -m)" = x86_64 ] || { echo "build/flatpak/build.sh: x86_64 only" >&2; exit 1; }

# The pinned runtimes, installed for this user and checked by commit. Without their
# related refs (GL drivers, codecs, locales): the build needs none of them.
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
while read -r ref commit; do
  case "$ref" in '' | '#'*) continue ;; esac
  [[ "$commit" =~ ^[0-9a-f]{64}$ ]] || { echo "runtimes.txt: bad commit for $ref" >&2; exit 1; }
  name="${ref#runtime/}"
  if ! flatpak info --user "$name" >/dev/null 2>&1; then
    flatpak install --user -y --noninteractive --no-related flathub "$ref"
  fi
  installed="$(flatpak info --user --show-commit "$name")"
  if [ "$installed" != "$commit" ]; then
    flatpak update --user -y --noninteractive --no-related --commit="$commit" "$ref"
    installed="$(flatpak info --user --show-commit "$name")"
  fi
  [ "$installed" = "$commit" ] ||
    { echo "build/flatpak/build.sh: $ref is at $installed, not the pinned $commit" >&2; exit 1; }
done < "$here/runtimes.txt"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
src="$work/src"
mkdir -p "$src"

# This tree's files as git lists them (committed or not, ignored ones left out).
git ls-files -z --cached --others --exclude-standard |
  tar --null -T - -cf - | tar -xf - -C "$src"
cp -a node_modules "$src/node_modules"
# The version being built, in the metainfo that software centres show.
version="$(node -p "require('./package.json').version")"
date="$(git log -1 --format=%cs)"
metainfo="$src/src-tauri/linux/$app_id.metainfo.xml"
sed -i "s|^    <!-- build/flatpak/build.sh writes the version it builds here. -->$|    <release version=\"$version\" date=\"$date\" />|" "$metainfo"
sed -i "s|<launchable type=\"desktop-id\">Fenek Launcher.desktop</launchable>|<launchable type=\"desktop-id\">$app_id.desktop</launchable>|" "$metainfo"
grep -q "<launchable type=\"desktop-id\">$app_id.desktop</launchable>" "$metainfo" ||
  { echo "build/flatpak/build.sh: no launchable line in the metainfo" >&2; exit 1; }
grep -q "<release version=\"$version\"" "$metainfo" ||
  { echo "build/flatpak/build.sh: no release line in the metainfo" >&2; exit 1; }
appstreamcli validate --no-net "$metainfo"
cargo vendor --locked --manifest-path src-tauri/Cargo.toml "$src/vendor" > /dev/null
# Cargo.lock names crates.io only (no git sources), so the vendored folder stands in for it.
mkdir -p "$src/.cargo"
printf '%s\n' '[source.crates-io]' 'replace-with = "vendored-sources"' \
  '[source.vendored-sources]' 'directory = "vendor"' > "$src/.cargo/config.toml"

# The release settings go into a private file beside the sources that the build command
# reads, never into the manifest: flatpak-builder ships the manifest it used in the app
# (/app/manifest.json). A check's lighter release profile (CARGO_PROFILE_RELEASE_*, as
# CI uses) goes there too.
manifest="$work/$app_id.yml"
cp "$here/$app_id.yml" "$manifest"
settings="$src/.build-env"
install -m 600 /dev/null "$settings"
names=(LAUNCHER_MSA_CLIENT_ID LAUNCHER_UPDATE_PUBKEY LAUNCHER_DISCORD_APP_ID
  LAUNCHER_GOOGLE_CLIENT_ID LAUNCHER_GOOGLE_CLIENT_SECRET
  CARGO_PROFILE_RELEASE_LTO CARGO_PROFILE_RELEASE_CODEGEN_UNITS)
for name in "${names[@]}"; do
  value="${!name:-}"
  [ -n "$value" ] || continue
  [[ "$value" =~ ^[A-Za-z0-9+/=._-]{1,512}$ ]] || { echo "$name has another shape" >&2; exit 1; }
  printf "%s='%s'\n" "$name" "$value" >> "$settings"
done

flatpak-builder --user --disable-rofiles-fuse --force-clean --disable-download \
  --state-dir="$work/state" \
  --repo="$work/repo" --default-branch=stable "$work/build" "$manifest"

mkdir -p "$out"
commit="$(ostree --repo="$work/repo" rev-parse "app/$app_id/x86_64/stable")"
# No setting's value in what the app ships.
shipped="$(ostree --repo="$work/repo" cat "$commit" /files/manifest.json)"
for name in "${names[@]}"; do
  value="${!name:-}"
  if [ -n "$value" ] && grep -qF -- "$value" <<< "$shipped"; then
    echo "build/flatpak/build.sh: $name is in the shipped manifest" >&2
    exit 1
  fi
done
# The app's ref alone, in a repository of its own: flatpak-builder's also holds the
# .Debug and .Locale extensions and the AppStream branches, which the update service
# refuses (services/upd/src/flatpak.rs). Its summary, index and subset summary name the
# app alone.
ostree --repo="$work/app-repo" init --mode=archive-z2
ostree --repo="$work/app-repo" pull-local "$work/repo" "app/$app_id/x86_64/stable"
flatpak build-update-repo --no-update-appstream "$work/app-repo"
refs="$(ostree --repo="$work/app-repo" refs)"
[ "$refs" = "app/$app_id/x86_64/stable" ] || { echo "the app's repository holds other refs" >&2; exit 1; }
for file in summary summary.idx; do
  [ -f "$work/app-repo/$file" ] || { echo "the app's repository has no $file" >&2; exit 1; }
done
rm -rf "$work/repo"
mv "$work/app-repo" "$work/repo"
# The unsigned repository for the update service to check and sign; players never get a bundle.
tar -C "$work" --sort=name -cf "$out/Fenek-Launcher_${version}_x86_64.flatpak-repo.tar" repo
echo "$commit" > "$out/Fenek-Launcher_${version}_x86_64.flatpak-commit.txt"
echo "Flatpak commit $commit"
