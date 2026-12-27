# Fenek Launcher

Source code of [Fenek Launcher](https://fenek.to/), a free Minecraft launcher for
Windows, macOS, Linux and Android. It plays any version of Minecraft: Java Edition, adds
mods, modpacks, shaders and texture packs in one click, and opens your world to friends
without a server. On Android it runs Java Edition itself, with mods.

[Download](https://fenek.to/download/) · [Help](https://fenek.to/help/) ·
[Is it safe?](https://fenek.to/safe/) ·
[Java Edition on Android](https://fenek.to/android/)

> Not affiliated with or endorsed by Mojang Studios or Microsoft. Contains no Minecraft
> game files.

## What this repository is

A **publication repository**: each released version is one commit, tagged `v<version>`.
Development happens elsewhere; pull requests are not accepted here.

This is on purpose. Attacks that take over GitHub accounts, or slip a change into a
project through a pull request or its automation, have become common, and a launcher
runs on players' computers, many of them children's. So this repository is kept as
small a target as we can make it:

- **Nothing here can change the launcher.** No signing key and no secret is here. Every
  version is built here in the open, and GitHub attests each file; the Mac and Android
  files are then signed elsewhere, and the launcher accepts an update only with our
  signature for that exact version and system. A version is released only when its tag
  here is exactly the code we published, so even a taken-over account here could not
  ship one.
- **No outside code comes in.** Without pull requests there is nothing to review in a
  hurry and no way for someone else's commit to land. Found a problem? See
  [SECURITY.md](SECURITY.md) or open an issue.
- **One account, one commit per version.** Every commit comes from this one account,
  which signs in with a passkey; `main` and the version tags are locked against
  rewriting and deleting, so a published version never changes afterwards.
- **You can check what you run.** The code of every version is here, and the hashes
  in each release tie it to the files on fenek.to.

**Always check hashes.** Download the launcher only from [fenek.to](https://fenek.to/),
then compare the file's SHA-256 with the one listed in the release `v<version>` here.
The Windows and Linux files on fenek.to are the ones built here, byte for byte; the Mac
and Android ones are those builds with our signature. [VERIFY.md](VERIFY.md) shows how
to check either.

## Structure

| Path                          | What it does                                                                                                        |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `src/`                        | The interface: React and TypeScript                                                                                 |
| `src-tauri/`                  | The launcher's core in Rust (installs, launches, updates, accounts) and the Android app                             |
| `crates/setup/`               | The Windows installer                                                                                               |
| `crates/game-sandbox/`        | Runs mods in a sandbox on Windows, macOS and Linux                                                                  |
| `crates/` (others)            | Small parts of the core: process tree, data folder, screen reader, crash alert                                      |
| `mod/`                        | The skins mod: shows players' HD and animated skins and capes in game, for Fabric, Forge, NeoForge and a Java agent |
| `java/legacy-tweaker/`        | Starts Minecraft before 1.6 with its own game folder                                                                |
| `java/compat-agent/`          | A Java agent in the game: compatibility fixes and the gate of worlds hosted for friends                             |
| `android/`                    | The phone's game host, and the patches of Java and Mesa it is built with                                            |
| `shared/`                     | Data formats shared with the launcher's services                                                                    |
| `data/`, `assets/`, `public/` | Built-in lists, icons and pictures                                                                                  |
| `build/`                      | The packages' build for each system, as the `Build` workflow runs it                                                |

## Build

Node.js (version in `.nvmrc`), Rust (`rust-toolchain.toml`); on Linux, the WebKitGTK
packages Tauri lists.

```sh
npm ci && npm test && npx tauri build
```

The release packages come from the [`build/`](build/) scripts, as the
[Build](.github/workflows/build.yml) workflow runs them.

## Security and license

Report vulnerabilities privately: [SECURITY.md](SECURITY.md). License: AGPL-3.0-only
with an additional permission for Minecraft and its mod loaders ([LICENSE](LICENSE),
[NOTICE](NOTICE)).
