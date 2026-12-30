# Fenek Launcher: open-source Minecraft launcher with mods

Fenek Launcher is a free, open-source launcher for Minecraft: Java Edition. It installs
mods and modpacks from CurseForge and Modrinth, lets friends join your modded world without
a server, and runs on Windows, macOS, Linux and Android.

**[Download](https://fenek.to/download/)** · [Help](https://fenek.to/help/) ·
[What's new](https://fenek.to/changelog/) · [Is it safe?](https://fenek.to/safe/) ·
[Compare launchers](https://fenek.to/compare/)

![The mods catalog in Fenek Launcher, with mods from CurseForge and Modrinth](.github/pictures/minecraft-mods.webp)

## What Fenek Launcher can do

**Mods and versions**

- **CurseForge and Modrinth in one search:** mods, modpacks, shaders, resource packs and maps.
  The libraries a mod needs are added for you.
- **Every Java Edition version:** releases, snapshots, betas and alphas, with Fabric, Forge,
  NeoForge, Quilt, OptiFine or, on computers, LabyMod. The right Java comes with the game.
- **Import** from 18 launchers, including Prism Launcher, MultiMC, CurseForge and TLauncher.

**Friends and servers**

- **Free worlds with friends:** send a code, and your friend joins your world with the same
  mods. You don't pay for a server.
- **Share a modpack by code:** friends get the same installation and its updates.
- **Friends list, chat and voice calls** in the launcher.
- **Server catalog:** choose a server, and the right version is installed and joined for you.

**Skins and achievements**

- **Free 3D cosmetics:** wings, hats, ears and tails, plus a skin and cape editor.
- **Achievements** from the game, your mods and the launcher. Some unlock new cosmetics.

**Speed and fixes**

- **Smooth play:** one switch for more FPS, with settings that suit your computer or phone.
- **Crash help:** it reads the crash report and shows which mod is the likely cause. Fenek, the
  built-in assistant, answers your questions.
- **Backups** of worlds and installations, and a way back after you change mods.
- **RTX Remix** for Minecraft 1.21.1 on Windows in one click.

**Phones, Steam Deck and families**

- **Java Edition on Android**, with mods, touch controls and gamepads. A QR code moves an
  installation from your computer to your phone.
- **Steam Deck and gamepads:** you can use the whole launcher with a controller.
- **Parental controls:** a PIN, daily time limits, a bedtime and a safe chat.
- **Mod sandbox:** an option on computers that keeps the game inside its own folders.
- **64 languages** and settings that follow your account to other devices.

|                                                                                                                           |                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| ![A Minecraft character with phoenix wings and a wizard hat in Fenek Launcher](.github/pictures/minecraft-cosmetics.webp) | ![Minecraft achievements and their rewards in Fenek Launcher](.github/pictures/minecraft-achievements.webp) |
| ![Worlds with friends in Fenek Launcher](.github/pictures/minecraft-with-friends.webp)                                    | ![Fenek Launcher names two mods that can't run together](.github/pictures/minecraft-crash-help.webp)        |

## Questions players ask

### How do I install mods in Minecraft: Java Edition?

1. In Fenek Launcher, open Installations, press "New installation" and choose a Minecraft
   version and a mod loader, such as Fabric.
2. Open Mods, choose that installation at the top and add the mods you want.
3. Press Play.

You don't need to download Java or move any files yourself.

### How can I play modded Minecraft with friends for free, without a server?

You and your friend each need a free Fenek account. In Fenek Launcher, open Worlds, choose
your world and press "Open for friends". Then create a code and send it. The world runs on
your computer, so there's no server to rent and no ports to open.

### Is there a Minecraft launcher for Linux with mods?

Yes. Fenek Launcher comes as an AppImage, a .deb, an .rpm and a Flatpak, for x86-64, and all but
the Flatpak for ARM64 too. On a Steam Deck it works with the Deck's buttons.

### Can I play Minecraft: Java Edition with mods on Android?

Yes. Fenek Launcher runs the real Java Edition, not Bedrock, on 64-bit phones with Android 8
or newer. 4 GB of memory or more is best. You can also move an installation from your computer
to your phone with a QR code.

### Why does Minecraft crash with mods?

Usually a mod doesn't match the game version, two mods clash, or the game runs out of memory.
After a crash, Fenek Launcher reads the report, tells you which of these it was and which mods
it points to.

### How do I get free wings and hats in Minecraft?

Open Skins in Fenek Launcher, then Cosmetics. All of them are free, and there's nothing to
buy: wear some right away and earn the rest with achievements. They show in the game when you
play with a free Fenek account. With a Microsoft account, you keep your usual skin.

### Is Fenek Launcher safe?

You can check it yourself. The launcher's code is here, every version is built here in the open, and
antivirus reports for the current files are at [fenek.to/safe](https://fenek.to/safe/). You
sign in to Microsoft on Microsoft's own page, so Fenek Launcher never sees that password.

### Where can I download a free Minecraft launcher for Windows?

Fenek Launcher is free to download and install on Windows:

1. Open [fenek.to/download](https://fenek.to/download/) and download the Windows file.
2. Run it. The installer sets everything up, and you don't need to install Java.
3. Open Fenek Launcher, choose a Minecraft version or a modpack and press Play.

There are free versions for macOS, Linux and Android too. Fenek Launcher shows ads for
Minecraft servers, always labeled as ads.

> Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
> Contains no Minecraft game files.

## What this repository is

A **publication repository**: each released version is one commit, tagged `v<version>`.
Development happens elsewhere; pull requests are not accepted here.

This is on purpose. Attacks that take over GitHub accounts, or slip a change into a
project through a pull request or its automation, have become common, and a launcher
runs on players' computers, many of them children's. So this repository is kept as
small a target as we can make it:

- **Nothing here can change the launcher.** No signing key and no secret is here. Every
  version is built here in the open, and GitHub attests each file; the Windows, Mac and
  Android files are then signed elsewhere, and the launcher accepts an update only with our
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
The Linux files on fenek.to are the ones built here, byte for byte; the Windows, Mac and
Android ones are those builds with our signature. [VERIFY.md](VERIFY.md) shows how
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
