# Checking a download

Every version is built here, from its tag, by the [Build](.github/workflows/build.yml)
workflow on GitHub's own machines, and GitHub attests each file: which workflow made it,
from which commit. The launcher's developers then sign the Mac and Android files (an
Apple Developer ID and Android's release key) and publish them on https://fenek.to. The
signing keys are never in this repository.

You need the [GitHub CLI](https://cli.github.com) for the attestation and `sha256sum`
(on a Mac `shasum -a 256`, in PowerShell `Get-FileHash`) for the sums. The files are in
this repository's release of the version: the site's files, their unsigned builds (named
`unsigned-…`), and `SHA256SUMS`, which is also https://fenek.to/sha256sums.txt.

## Windows and Linux

The file you downloaded is the one built here, byte for byte:

```sh
v=1.0.1   # the version you downloaded
sha256sum Fenek-Launcher_${v}_Windows-x64.exe   # the same as in SHA256SUMS
gh attestation verify Fenek-Launcher_${v}_Windows-x64.exe --repo fenekdeploy/launcher
```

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

## Building it yourself

The [`build/`](build/) scripts are the whole build, the same steps the workflow runs;
[Build](.github/workflows/build.yml) shows the machine and tools for each system.
