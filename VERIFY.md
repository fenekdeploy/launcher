# Checking a download

Every version is built here, from its tag, by the [Build](.github/workflows/build.yml)
workflow on GitHub's own machines, and GitHub attests each file: which workflow made it,
from which commit. The launcher's developers then sign the Mac, Windows and Android files
(an Apple Developer ID, a code signing certificate for Windows and Android's release key)
and publish them on https://fenek.to. The
signing keys are never in this repository.

You need the [GitHub CLI](https://cli.github.com) for the attestation and `sha256sum`
(on a Mac `shasum -a 256`, in PowerShell `Get-FileHash`) for the sums. The files are in
this repository's release of the version: the site's files, their unsigned builds (named
`unsigned-…`), and `SHA256SUMS`, which is also https://fenek.to/sha256sums.txt.

## Linux

The file you downloaded is the one built here, byte for byte:

```sh
v=1.0.1   # the version you downloaded
sha256sum Fenek-Launcher_${v}_amd64.deb   # the same as in SHA256SUMS
gh attestation verify Fenek-Launcher_${v}_amd64.deb --repo fenekdeploy/launcher
```

## Windows

Each program is signed, so the packages are made again around the signed launcher: the
NSIS package (`…-update.exe`, which the updater installs) and the installer that holds it.
The launcher inside is the one built here with a signature added and nothing else. With
[7-Zip](https://www.7-zip.org) and Node 18 or later:

```sh
v=1.0.1   # the version you downloaded
gh attestation verify symbols-windows-x64.tar.gz --repo fenekdeploy/launcher
tar -xzf symbols-windows-x64.tar.gz rust/launcher.exe          # the launcher built here
7z e -osigned Fenek-Launcher_${v}_Windows-x64-update.exe launcher.exe
node build/verify-windows.mjs same signed/launcher.exe rust/launcher.exe
node build/verify-windows.mjs holds Fenek-Launcher_${v}_Windows-x64.exe Fenek-Launcher_${v}_Windows-x64-update.exe
```

[`build/verify-windows.mjs`](build/verify-windows.mjs) checks that the signed launcher is
the same bytes as the unsigned one but for the header's checksum and the signature, and
that the installer carries the updater's package. The NSIS script and our installer are
this tag's `src-tauri/nsis/` and `crates/setup/` (`build/windows.sh`).

## Android

The APK is the unsigned build with a signature added. `apksigcopier` (the tool F-Droid
uses for reproducible builds) checks that nothing else differs:

```sh
v=1.0.1   # the version you downloaded
gh attestation verify unsigned-Fenek-Launcher_${v}_Android.apk --repo fenekdeploy/launcher
pip install apksigcopier
apksigcopier compare Fenek-Launcher_${v}_Android.apk --unsigned unsigned-Fenek-Launcher_${v}_Android.apk && echo same
```

## Mac

Signing and notarizing change the files inside the app, and the DMG is made again around
the signed app. So compare the apps: with the signature taken off both, they must be the
same, file for file. On a Mac:

```sh
v=1.0.1   # the version you downloaded
gh attestation verify unsigned-Fenek-Launcher_${v}_aarch64.dmg --repo fenekdeploy/launcher
bash build/verify-macos.sh Fenek-Launcher_${v}_aarch64.dmg unsigned-Fenek-Launcher_${v}_aarch64.dmg
```

[`build/verify-macos.sh`](build/verify-macos.sh) copies both apps out of their DMGs,
removes the signatures (`codesign --remove-signature` on every program and library, and
the `_CodeSignature` folders) and compares what is left.

## The skins mod

The launcher adds its skins mod (`fenekskins-*.jar`, from [`mod/`](mod/)) to the game. It
downloads the jars from the launcher's update server by a list signed with the launcher's
update key, and checks each jar's SHA-256 against that list. The mod is built here too, for
every version, from the tag's `mod/` code, and the Build workflow's `skins-mod-check` job
compares those jars with the ones the list names
([`.github/skins-mod-check.py`](.github/skins-mod-check.py)). A jar is either the same,
byte for byte, or the jar of an older mod version whose code is the same, with only the
version in the loader's metadata different: a mod release keeps such a jar instead of
building a new one. The result is `skins-mod-check.txt` in the release; the jars built here
are the `skins-mod-built-*.tar.gz` files, each jar attested:

```sh
tar -xzf skins-mod-built-mc-1.21.11.tar.gz
gh attestation verify fenekskins-fabric-1.21.11-*.jar --repo fenekdeploy/launcher
```

## Building it yourself

The [`build/`](build/) scripts are the whole build, the same steps the workflow runs;
[Build](.github/workflows/build.yml) shows the machine and tools for each system.
