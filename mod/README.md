# Fenek Skins

The launcher's own skins mod: a launcher account's skin and
cape by nick from `https://skins.lapi.sh`, HD (64×64 × 1, 2, 4 or 8) and animated
(a vertical strip of up to 32 frames). It only replaces a player's skin when the game has
none for them: a profile without textures whose UUID is not a Mojang one (version 4).

## Layout

- `link/`: Fenek Link, a separate server-side mod, not part of the skins mod. One
  plain Java 8 jar (`fenekskins-link-<version>.jar`) for every Fabric and NeoForge server:
  each loader finds its entry point (`FabricEntry`, `NeoForgeEntry`) by its own metadata,
  and the code reaches the loader only by reflection, compiled against small stand-ins of
  the two entry types (`src/stubs`). At a dedicated server's start it reads
  `config/fenek-link.properties` (the server's catalog number and its key, from the
  launcher) and sends each top-level jar of `mods/`, by the id and version its
  `fabric.mod.json` or `mods.toml` gives and its SHA-512 and SHA-1, with the game's and
  the loader's versions, to
  `monitor.lapi.sh/v1/listings/<number>/link`. The answer names, once the pack is made,
  the mods a player needs and the play link's name: `Joins` turns away at the door a
  vanilla game, or a game from Fenek whose `minecraft:mod_list` (26.4 on) lacks one,
  with the names and the link in the player's language (`Gate`, `Hint`, `Words` with the
  `link.*` words of `core/texts`). On the player's side the skins mod fills that list
  on Fabric 26.4 on (`mc-kept/26.4/screen` `ModListMixin`, from `core` `LoadedMods`,
  which `FabricEntry` fills from the loader); 26.1 to 26.3 have no such list and an empty
  `ModListMixin` for the shared mixin config.
- `core/`: plain Java 8 with no game classes: the API client, the disk cache by
  SHA-256, the texture rules, frame timing, the glow mask in a texture's PNG (`Glow`)
  and the whose-skin rule. Its tests run in `build`.
- Glowing skins: each game layer's `FenekSkins` registers each frame's glow (the frame's
  colours with the mask's level as their opacity) and a mixin into the player renderer's
  constructor (`AvatarRendererMixin`, `PlayerRendererMixin` before 1.21.9) adds
  `GlowLayer` to it; `CapeLayerMixin` draws the cape again in its glow. `GlowLayer` and
  `CapeLayerMixin` call the game's drawing, so 26.x (`mc-26.3/screen`), the newest test
  build and 26.4 (`mc-kept/26.4/screen`), 1.21.11 (`mc-1.21.11/common`), 1.21.9 to 1.21.10, 1.21.5 to
  1.21.8, 1.21.2 to 1.21.4, 1.20.2 to 1.21.1, 1.15 to 1.20.1, 1.14.x and 1.13.2 each have
  their own; 1.20.2 to 1.21.1 draws the model's parts one by one, as its one jar serves
  releases whose whole-model draw differs. 1.15 to 1.20.1 keep theirs in
  `mc-1.16.5-1.20.1/common/src/glow` and 1.14.x, which draws with GL's own state, in
  `mc-1.14.4-1.15.2/common/src/glow` (`glow` in a jar's gradle.properties names the
  folder); their Mixins that add it are `mc-1.16.5-1.20.1/common/src/glow-mixins`. Forge
  1.13.2 to 1.16.4 has no Mixin: `fenekskins-glow.js` (in `mc-1.14.4-1.15.2/forge` and
  `mc-1.13.2/forge`) adds the layer in the player renderer's constructor and calls
  `GlowLayer.cape` with the cape's draw. Without a loader the 26.x agent does
  the same: `Agent.glowLayer` ends `AvatarRenderer`'s constructors by adding the layer and
  `Agent.glowCape` sends the cape's draw through `AgentHooks.cape`. The agents of 1.15 to
  1.21.11 swap the calls that draw a living thing and a cape for the hooks in their
  layer's `GlowTargets` (`src/agent-glow`, `glow_targets` in `agents/<release>`), which
  draw as always and then the glow; `GuardAgent` makes those swaps as it does the guard's.
  The 1.14.x agents' `GlowTargets` (`mc-1.14.4-1.15.2/common/src/agent-glow`) give each
  player renderer the layer from the first call of its public draw, as the renderer's own
  model draw is protected. 1.8.9 to 1.12.2 (`mc-1.12.2/forge`) and 1.13.2 have a layer of
  the same kind: Forge's entry point gives it to each player renderer before 1.13 (the
  coremod after), and `GlowTransformer` swaps the cape's draw for `GlowLayer.cape`. 1.7.10
  has no layers: its `GlowTransformer` swaps the living renderer's model draw and the
  player renderer's cape draw for `GlowLayer.body` and `GlowLayer.cape`. Their agents'
  `GlowTargets` are in each folder's `src/agent-glow` (`glow_targets` in
  `agents/<release>`); 1.7.10's names the renderers' protected methods from nested
  classes of their kind, which `GuardAgent` reads too.
- The waving cape: `CapeWave` in `core/` gives the turn of each of the cape's 16
  rows from the moment and the player's movement; `WavyCape` (`mc-26.3/screen`, the newest
  test build's and 26.4's copy in `mc-kept/26.4/screen`, and one in each `common` of 1.21.2 to 1.21.11)
  draws the game's cape box as those strips in place of the game's one board, from
  `CapeLayerMixin`, the agents' cape hooks (`AgentHooks.cape`, `GlowTargets.cape`) and
  `GlowLayer.cape`, so the glow waves with it. 1.21.2 to 1.21.8 draw the strips into the
  cape's buffer at once; 1.20.2 to 1.21.1 (`mc-1.21.1/common`) draw it as a chain of 16
  one-row model parts. 1.7.10 to 1.20.1 draw the strips' faces from `CapeWave.faces` in
  their own `WavyCape` (one in `mc-1.7.10`, `mc-1.12.2` for 1.8.9 to 1.12.2, `mc-1.13.2`, and
  `src/glow` of `mc-1.14.4-1.15.2/common` and `mc-1.16.5-1.20.1/common`).
- Render scale (being measured): with `-Dfenekskins.scale=<percent>` (50 to 99) the
  1.21 and 1.21.1 Fabric, NeoForge and Forge jars draw the world into a smaller picture
  (`RenderScale`, `RenderScaleMixin` in `mc-1.21.1/common`) and stretch it over the game's
  own before the interface draws at full size; off with Fabulous graphics and with Iris.
  The launcher passes nothing yet: the Retina workflow's compare "scale" measures it.
- Cosmetics: a profile's `decor` lists the items a player wears (`Decor` in
  `core/`); `Skins` fetches each model (`DecorModel`, checked against its hash and bounds)
  and texture (kind `DECOR`, a strip of square frames with its glow mask) and hands them
  to the game's side through `Sink.decor`. `DecorModel.emit` gives every face of the item
  at a moment: bones hung from the head, body or an arm, turned by the item's animation.
  `DecorLayer` (`mc-26.3/screen`, copies in `mc-kept/26.4/screen`, `mc-1.21.11/common`
  and each `mc-1.21.*` band, a render layer drawing into buffers from 1.21.2 to 1.21.8,
  one-face cubes of the game's model parts drawn by `GlowLayer.body` in 1.20.2-1.21.1,
  whole vertices from `GlowLayer.body` in 1.15-1.20.1, the parts and pose matrix found
  by type there)
  hangs them on the parts as they stand, again at full light where the glow mask lights
  them; a helmet hides head items, elytra back items, invisibility all. The 26.x agent
  adds the layer with `AgentHooks.decorLayer`, the 1.21.2-1.21.11 agents draw it from
  `GlowTargets.body`, as do the 1.15-1.20.6 agents through `GlowLayer.body`. Releases
  before 1.15 (GL's own matrix, no pose stack) send the faces to GL from their glow layer,
  on each part's own move and turn: `mc-1.14.4-1.15.2/common/src/glow` for 1.14,
  `mc-1.13.2/forge`, `mc-1.12.2/forge` for 1.8.9 to 1.12.2 (armour read by item number) and
  `mc-1.7.10/forge`.
- `mc-<versions>/common/`: the game hook for the game versions in the folder's name,
  which share the same game code (a Mixin into `PlayerInfo.getSkin()`), written once in
  Mojang names. `mc-1.21.11` takes its code from `mc-26.3/common`.
- `mc-26.3/across/`: the game calls whose shape changed within 26.1 to 26.3, which one jar
  runs in (a model submitted with or without a crumbling overlay, a screen set by
  `Minecraft` or by `Gui`); the Mixins into such methods go in for each shape, as optional
  hooks.
- `mc-snapshot/{fabric,agent}/`: the newest snapshot only, built from `mc-26.3`'s
  sources by its scripts; only gradle.properties name the snapshot. A newer snapshot
  replaces it there, in `builds.json` and in the launcher's `BUILDS`. Snapshots have no
  Forge, and NeoForge's come weeks later, so only Fabric and the agent.
- `mc-kept/<release>/{fabric,agent}/`: releases the slot held, kept once it moved on
  ("Releases kept from the slot"), with their own code in `screen/` and `common/`.
- `mc-<versions>/{fabric,neoforge,forge}/`: thin entry points, one jar per loader for
  every version in the folder's name (`fenekskins-<loader>-<first>-<last>.jar`). Each
  loader build takes `core` and `common` as its own sources, so every jar stands alone.
  The Fabric jar also runs on Quilt.
- `mc-1.16.5-1.20.1/`: one plain Java 8 game layer for 1.14.4 to 1.20.1. What it uses keeps
  its intermediary names (Fabric) and SRG names (Forge 1.17.1 on) from release to
  release, so the jar built against 1.20.1 is byte for byte the one built against any of
  them: one Fabric jar serves 1.15.2 to 1.20.1 and one Forge jar 1.17.1 to 1.20.1
  (ModDevGradle's legacy plugin, reobfuscated to SRG). Forge 1.16.5 (Mixin) has a jar
  of its own (Architectury Loom). Each is a project in the folder of the release it is
  built against, whose gradle.properties name its band and range.
- `mc-1.14.4-1.15.2/`: the rest of that layer's releases. Before 1.15.2 the game registers
  a texture through another method, so Fabric has a jar for 1.14 to 1.14.4 and one for 1.15
  to 1.15.1 (built by `mc-1.16.5-1.20.1/fabric/fabric.gradle`). Forge has no Mixin before
  1.16.1 (and not in its first builds), so its jars for 1.14.2 to 1.14.4, 1.15 to 1.15.1
  and 1.15.2 to 1.16.4 (Architectury Loom, one per band, as the layer's SRG names and the
  texture method differ between them) carry a JavaScript coremod (`META-INF/coremods.json`) that rewrites the same getters. It
  runs in Java 8's Nashorn, so it is ES5 only (CI compiles it there).
- 1.20.2 to 1.20.6 use `mc-1.21.1/common` (the skin is a `PlayerSkin` from 1.20.2 on): its
  Fabric jar serves 1.20.2 to 1.21.1 and its NeoForge jar 1.20.5 to 1.21.1.
  `mc-1.20.2-1.20.6/` builds the rest with Architectury Loom (`arch.gradle`): Forge
  1.20.2 to 1.20.4 (SRG names, which keep their numbers across these releases), Forge
  1.20.6 to 1.21 (Forge 50 and 51)
  and NeoForge 1.20.2 to 1.20.4 (Mojang names; NeoForge before 20.5 reads
  `mods.toml`).
- `mc-1.12.2/forge/`: Forge 1.12.2 has no Mixin, so the hook is a coremod: an ASM
  transformer that passes `NetworkPlayerInfo`'s skin, cape, elytra and model through
  `FenekSkins` (methods matched by MCP name in development, SRG name in a released
  game). Built with RetroFuturaGradle; the jar to ship is the reobfuscated one, not
  `-dev`.
- `mc-1.8.9/forge/`: the same coremod and `FenekSkins` (sources taken from
  `mc-1.12.2/forge/`, whose SRG names 1.8.9 to 1.11.2 share), built with Unimined (Forge
  11.15.1.2318, MCP stable 22). Its `build.gradle` also builds `mc-1.9.4/forge`,
  `mc-1.10.2/forge` and `mc-1.11.2/forge`, each against its own release (before 1.12 the
  game ships an older log4j) and with a loading plugin naming that release.
- `mc-1.13.2/forge/`: Forge 1.13.2 has no Mixin and 1.13.2 no Mojang names: a game layer
  of its own in MCP names (mc-1.16.5-1.20.1's, renamed) and the JavaScript coremod of
  1.14.4 on `NetworkPlayerInfo`'s package of then, built with Unimined (Forge 25.0.223,
  MCP stable 47). The 1.13.2 agent (`agents/1.13.2`, `agents/legacy.gradle`) uses that
  layer.
- `mc-1.7.10/forge/`: 1.7.10 has no `NetworkPlayerInfo`, so its transformer hooks
  `AbstractClientPlayer`'s skin, cape and has-cape getters. Its player model is 64x32:
  a skin is drawn to that size and its top half kept. No slim model. RetroFuturaGradle
  (MCP stable 12).
- The core uses Gson 2.2.4 and nothing newer from ASM than 5.0: Forge 1.7.10 and 1.8.9
  ship those.
- Java agents for the game with no mod loader
  (`-javaagent:fenekskins-agent-<version>.jar`). They rewrite `PlayerInfo`'s skin
  getters the way the Mixin does and use the same game layer, so HD and animation work
  too. 26.x names are not obfuscated: `mc-26.3/agent` rewrites the class with the JDK's
  class-file API. Older releases have one jar each (`agents/<version>/`, built by
  `agents/agent.gradle` from `agent/`), remapped to that release's names with its own
  ASM (relocated); it reads its targets from `AgentHooks.targets`, whose calls the
  remapping rewrites. 1.7.10 to 1.12.2 have no Mojang names: their agents
  (`agents/legacy.gradle`, Unimined) take the Forge jar's game layer in MCP names and
  `agents/legacy/<release>/AgentHooks.java`. 1.14 to 1.14.3 have no Mojang names but
  share Fabric's intermediary names with 1.14.4 for everything the agent touches:
  `agents/intermediary.gradle` remaps the 1.14.4 agent's intermediary jar to each. With OptiFine on its own the game runs in
  launchwrapper's class loader, which on Java 9 and newer does not see the agent's jar:
  the agent adds it there (`Agent.reach`) before the first rewritten class runs.
- `agents/frames/`: the frame counter of "Smooth play", one
  Java agent for every release and loader (`-javaagent:fenekskins-frames-<version>.jar=
<run folder>/frames.json`). It touches no game class: only the call that shows a frame
  (LWJGL 2's `Display.update(boolean)`, LWJGL 3's `glfwSwapBuffers`, SDL's
  `SDL_GL_SwapWindow`), where ASM (relocated) adds a count of frame times in 0.1 ms bins
  to two fields of that class, with no branch and nothing but `java.lang`, so it links in
  any class loader or module. A frame counts only while the player plays (`Play`):
  in a world with the mouse caught by the game (GLFW's disabled cursor, SDL's relative
  mouse mode in the window with the keyboard's focus, LWJGL 2's grabbed mouse in the
  active window) and with a key, a button or the mouse moved in the last 20 seconds, so
  menus, the pause screen, a window left and the game's own slower frames for a player
  who walked away are not counted. The thread that looks reads only state the window
  system keeps in memory; what it cannot read counts every frame, and
  `-Dfenekskins.frames=all` (the Game test's bot) counts them all. A thread of its own
  writes the counts and the seconds played after a minute of warm-up, every 10 seconds
  and at exit; the launcher reads them when the game ends.
  Nothing leaves the computer. With `-Dfenekskins.retina=off` (the Mac's "Retina
  sharpness" off) it also makes the game's window draw one pixel a point: GLFW's
  `nglfwCreateWindow` first sets the `GLFW_COCOA_RETINA_FRAMEBUFFER` hint to false, both
  framebuffer-size calls and LWJGL 3.3's size callback give the window's size (GLFW 3.4
  on a Mac reports the backing store's otherwise), and SDL's `nSDL_CreateWindow` (26.x)
  drops `SDL_WINDOW_HIGH_PIXEL_DENSITY` from its flags. On Windows the same switch makes
  the window at 96 DPI instead: just before GLFW or SDL makes it, the thread stops being
  aware of the screen's scale (`SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE)`
  through LWJGL's `User32`, in a catch for a Windows without the call), so on a screen
  scaled past 100 % the game draws its size in points and Windows stretches it. The
  launcher does not give it on Windows yet; the Retina workflow's Windows machine measures
  it.
  It is not in `builds.json`: the signed list names the game
  builds only, and the launcher pins this jar itself (`FRAMES` in
  `src-tauri/src/skins_mod.rs`).

- `guard/`: "Stop the broken thing", below.

- `gametest/`: the test bot for the Game test workflow, never shipped
  to players: a plain Java core (`gametest/core`, the scenario and its checks) and a thin
  game layer per tested version with a Mixin into `Minecraft.tick()`, built for each
  loader as `launchergametest-<loader>-<game version>.jar`. It does nothing unless the
  game is started with `-Dlaunchergametest.out=<folder>`.

## Beside other mods

Nothing we draw on a player is worth the player's game. The waving cape, the glow and the
cosmetics go through `core/…/core/Looks.java` (`GlowLayer.draw` from 1.16.5 on, which also puts
the pose stack back): an error in one, ours or of a mod that changed the same player, turns
that part off until the game closes, says so once in the log and leaves the game's own look.

- `-Dfenekskins.looks.off=cape,glow,decor` (or `all`) starts the game without those parts;
  skins stay.
- A hook that replaces a call (`@Redirect`) has `require = 0` and priority 500: where another
  mod replaces the same call, that mod's stands and ours is skipped with a warning. Two
  redirects at the same priority keep the first, which took Physics Mod's cloth cape away;
  a required one that lost would stop the game. So for the cape and the guard.
- Where our answer has to stand, no call is replaced at all. Mods for playing over the
  internet (e4all) redirect the login's question "is this server in online mode", so for a
  friend's login the hook names the login at the method's start (`Invite.login`) and changes
  what `MinecraftServer.usesAuthentication` returns: whoever asks it through gets our answer.
- "A friend has no rights" is answered at the start of the method and before every other mod
  (priority 500): Custom LAN answers there too, and a hook at the method's end never ran.
- `@Inject` at a method's head or end stays required: mods do not take those away, and
  a required hook tells us when a new release moved it.
- A skin of ours is a file of the game too from 26.4 on (`SkinFileMixin`, `Textures.file`):
  the game keeps no pixels of a texture there, and a mod that shapes the player by the skin
  (3D Skin Layers) asks for the file.
- To look at it beside other mods: the photo script `other-mods`.

## Stop the broken thing

When a mod's entity, block entity or inventory item throws from its tick, the game
crashes and the world often cannot be opened again. With `-Dfenekskins.guard=<file>`
(an absolute path), which the launcher passes only after the player pressed "Stop the
broken creature" for the installation and the world was copied, the mod catches that
throw instead, skips the thing's tick from then on and lists it in the file, one JSON line
per kind of thing: `kind` (`entity`, `block`, `item`), `id`, `dimension`, `x`, `y`, `z`
of the first, `error` (the class of the deepest cause, never its message), `count` and
`at`. Nothing is written to the world: a stopped thing stays as it was and ticks again in
a game without the flag. Only the game's own server (a singleplayer world or one opened to
LAN) is guarded, never the client's copy of another server's things, and never the player.
Out of memory and other errors of the machine still crash; past 64 kinds of thing or 4096
things the next one crashes as without the guard.

- `core/…/guard/Guard.java`: what was stopped and the file (plain Java 8).
- `guard/mojang/`: the hooks in Mojang names, which 1.16.5 to 26.x share: a `@Redirect`
  of the tick call in `Level.guardEntityTick` with `GuardHooks` around it, and the Mixin
  config `fenekskins.guard.mixins.json`, whose plugin applies it only with the flag.
  The block entity's and the item's ticks differ by release, one folder each: block
  entities in `LevelChunk.BoundTickingBlockEntity.tick` (`guard/bound/`, 1.17 on) or
  `Level.tickBlockEntities` (`guard/tickable/`, 1.16.5); items in `Inventory.tick` with an
  equipment slot (`guard/slot/`, 1.21.5 on) or a slot number (`guard/index/`, before).
  Every jar from 1.16.5 on takes them, Forge 1.16.5 with `tickable`. `GuardHooks` logs
  through Log4j: 1.16 has no SLF4J.
- The Fabric jar for 1.15.2 to 1.20.1 is built against 1.20.1, where 1.16's tickable block
  entity is gone: its own Mixin config (`guard/fabric-tickable/`) applies `bound` from 1.17
  only, and in 1.16 its plugin swaps the level's call to the tickable's tick in
  `Level.tickBlockEntities` for `TickableGuard`, by the intermediary names the entity's and
  the item's Mixins also keep from 1.15. 1.15 has no dimension key: `GuardDimension` finds
  the dimension's name there by its type.
- 1.14 to 1.15.2 take `tickable` and `index` with `guard/type-dimension/`, which names a
  dimension by its type. Their Forge jars and 1.13.2's have no Mixin: the coremod
  `fenekskins-guard.js` swaps the same calls, and 1.13.2 has `GuardHooks` of its own.
- Forge 1.7.10 to 1.12.2, which have no Mixin: the coremod's `GuardTransformer` swaps three
  calls for `GuardHooks` ones, with the same arguments on the stack, only with the flag:
  the entity's and the block entity's tick in `World.updateEntities` (`updateEntity`, and
  `ITickable.update` from 1.8.9 or `TileEntity.updateEntity` in 1.7.10) and the item's in
  `InventoryPlayer.decrementAnimations` (`ItemStack.updateAnimation`). 1.8.9 to 1.12.2
  share mc-1.12.2's hooks, with what 1.8.9 names otherwise in `src/tick/java`; 1.7.10 has
  its own. These games' names (`Pig`, `Chest`) become ids through `Guard.legacyId`.
- The game with no loader, 1.14 on: the agent's `GuardAgent` swaps the same three
  calls for `GuardSwaps` ones, which take the call's arguments and the object making it and
  go through `GuardHooks`. As with the skins' hooks, the names come from the remapped jar:
  `GuardTargets.targets` lists, in threes, the game's method, the call in it and the hook.
  One folder per shape, named by `guard_agent` in the release's gradle.properties:
  `guard/agent-tickable/` (1.14 to 1.16.5), `guard/agent-index/` (1.17 to 1.21.4) and
  `guard/agent-slot/` (1.21.5 on). A block entity's ticker is a private class, so its method
  is named by the interface it implements (`TickingBlockEntity.tick`). 26.x has its own
  `GuardAgent`, on the JDK's class-file API as the rest of its agent, and takes
  `guard/agent-slot/` as it is: its names are not obfuscated. 1.7.10 to 1.12.2 with no
  loader swap the coremod's three calls the same way, for the Forge jar's `GuardHooks`
  (`guard/agent-legacy/`), with `guard/agent-legacy-tickable/` (1.8.9 on) or
  `guard/agent-legacy-tile/` (1.7.10) and, where the Forge jar's `GuardGame` names Forge's
  own methods, `agents/legacy/guard-1.9.4-1.12.2/` (`tick_layer`); 1.13.2 has
  `guard/agent-legacy-1.13/`.
- `-Dfenekskins.skins=off` keeps the mod's skins off (`Nicks.ours`) when the launcher
  puts the mod in only for the guard, as the installation's skins are off.

## The invite door

`core/…/invite/` lets the launcher bring friends into a single-player world: a second
listener of the game's own on 127.0.0.1, which only the launcher's tunnel reaches.
Nothing happens unless the game starts with
`-Dfenekskins.share=<run>/share`, an absolute path to a folder the launcher made. The
launcher writes `request.json` there, the mod `game.json`; both sides write `<name>.tmp`
and rename it over the file, at most 4 KiB, UTF-8 JSON, `"v": 1`, unknown fields passed
over. The mod reads `request.json` four times a second, only as a regular file (no link
followed), and writes `game.json` on every change and at least every 5 seconds.

`request.json` (the launcher's):

```json
{
  "v": 1,
  "seq": 3,
  "folder": "New World",
  "save": true,
  "hold": false,
  "open": true,
  "nicks": ["Friend"],
  "key": "<64 hex>"
}
```

- `seq` a whole number up to 2^53−1; only one above the last `done` is taken, once the
  world is loaded. `folder` the open world's folder in `saves` (one path segment of 1 to
  128 characters, no control characters), else nothing is done and the error is
  `world_changed`.
- `save` saves the players and every level, flushed, then sets `saved`; `hold` turns the
  world's saving off (as `save-off`) until a request without it or the world unloads.
- `open: true` opens the door, or only takes the new `nicks` (a guest taken off the list is
  dropped); `open: false` closes it and drops its guests. `nicks` at most 32, each 3 to 16
  of `A-Z a-z 0-9 _`, none twice; `key` 32 bytes in lowercase hex, required with
  `open: true`.
- A known field missing, of the wrong type or size, or repeated, or anything after the
  object, makes the whole file no request: ignored, `done` stays.

`game.json` (the mod's):

```json
{
  "v": 1,
  "at": 1762560000000,
  "host": "Host",
  "world": { "folder": "New World", "name": "My world" },
  "open": { "port": 53417 },
  "players": ["Friend"],
  "done": 3,
  "saved": 3,
  "error": null
}
```

- `world` the open single-player world (its name cut to 64 characters, control characters
  out), or null; `open` while the door listens; `players` the guests in through it, at most
  8; `done` the last request acted on, also when it ended in an error; `saved` the last
  request whose save finished.
- `error` null or `world_changed`, `bind`, `lan` ("Open to LAN" is open with another
  game mode for new players, which guests would get), `unsupported` (an agent could not put
  every hook in); cleared by the next request that succeeds.
- A version without the door, or a game without the property, writes no `game.json`.

The tunnel writes one line before the game's bytes on each connection:
`lnch1 <nick> <expires ms> <nonce: 32 hex> <mac: 64 hex>\n`, mac = HMAC-SHA256(key,
`lnch1 <nick> <expires> <nonce>`), expiring at most 60 seconds ahead, each nonce once. The
nick `*` only asks the game's status (the launcher's ping); a guest's line is followed by a
login whose name is that nick, on the list and not the host's. A connection that fails any
of it, or takes more than 5 seconds or 16 KiB, is closed without a byte; 16 at a time, and
a ninth guest is turned away. A guest's nick keeps no rights until its connection has
closed, even while a closing door lets it go.

The game layer of each band gives `invite.Host` (`game/InviteHost.java`) and hooks four
methods: the in-memory listener's start (which world), the login's Mojang check (skipped
for a connection the gate passed), `IntegratedServer.isPublished` (true while the door is
open) and `PlayerList.isOp` (false for a guest); 26.x also the integrated server's rights
for a guest (`fenekskins.guests.mixins.json`, which 1.21.11's jars leave out). Mixin
requires every hook; an agent names each one it rewrote (`Invite.hook`) and the door opens
only with all of them. Bands: 1.7.10 to 26.x, all but Forge 1.14 to 1.14.3. Forge 1.14.4 to 1.16.4
has no Mixin, so there `fenekskins-invite-door.js` rewrites the hooks in (calling
`DoorHooks`) and marks each class it rewrote from the class's static initializer; Forge
1.14.2 and 1.14.3 run the 1.14.4 jar, whose level classes live in another package there,
so the door stays shut. 1.14 to 1.20.1 share one game layer, built against each
of them, so its `InviteHost` calls only what they all have and finds the rest by type: the
world's folder from the overworld's data storage, the forced game mode from the one
`GameType` field of `IntegratedServer` (1.17 on) or `PlayerList`, the name from
`level.dat`, the host from the client's user.

1.7.10 to 1.13.2 have no Mixin on any loader; `invite-legacy/` is their one game layer.
`InviteHost` and `DoorHooks` are shared, what a release names its own way is in its
`OldServer` (`mc-1.7.10`, `mc-1.8.9/forge/src/shot`, `mc-1.12.2/forge/src/shot` for 1.9.4 to
1.12.2, `mc-1.13.2`). The hooks come in through `InviteTransformer` on Forge 1.7.10 to 1.12.2,
`fenekskins-invite.js` on Forge 1.13.2 and the agents' `AgentHooks`. Beyond the hooks above
they have `stopping` (`NetworkSystem.terminateEndpoints`, the first thing a stopping server
does): 1.7.10 and 1.8.9 save nothing on leaving a world whose saving is held, so the hold is
let go there first, and without this hook nothing is held at all. 1.7.10's server takes no
tasks for its thread, so `ticked`, after each of its ticks, runs them. Chunks are written
there on a thread of their own: `saved` is set once that is done.

## "Open to LAN" without an account

With `-Dfenekskins.lan=on` a guest of the same network comes into a world opened with the
game's own "Open to LAN" without Mojang's check. `core/…/invite/Lan.java` decides, from the
guest's address, nick and the world's files, in one place for every release; who is still
checked is listed there. It is reached through the door's login hook (`Invite.auth`). A class of another
shape is left alone, and the game then checks everyone as before. The game test's bot opens its world to the network at
the end of the play and logs in three ways (check `lan`).

## "Invite friends" in the game's menus

`-Dfenekskins.menu` names the buttons the launcher answers: `pause` ("Invite friends" in the
pause menu, over "Save and Quit") and `lan` ("Invite a friend over the internet (Fenek)" on
"Open to LAN"), with a comma between them. `core/…/invite/Menu.java` shows them only in the player's own
world and only while the invite door can open there; without the property nothing is added.

`menu/` holds the code every release from 1.14 on shares: `InviteMenu` makes, places and
moves buttons by what the game's classes hold (types, parameters, known numbers), never by a
name that changed, and leaves the screen as it was when anything is not as expected. The end
of each screen's `init()` calls it: Mixins (`PauseMenuMixin`; `LanMenuMixin`; 26.x's
goes through `LanMenu` in `mc-26.3/across/`, because from 26.3 that screen is a part of "World
Options", a list that scrolls), the agents' hooks, whose targets are read from `MenuTargets`,
and `fenekskins-menu.js` on Forge 1.14.4 to 1.16.4. 1.7.10 to 1.13.2 have an `InviteMenu` of
their own in `invite-legacy/`, laid out alike, with the hooks at the end of `initGui()`.

A press writes `shot.json` as the screenshot words do (below), with `"act": "invite"` and no
`file`; the button says so when the launcher does not answer.

## Screenshot words

`core/…/shot/Shots.java` puts **[Copy]** and **[To a friend]** (in the game's language)
after the game's own "Saved screenshot" line, each with a hint, for the launcher to copy the picture or send it to a friend. Nothing is added unless the
game starts with `-Dfenekskins.share=<run>/share` (as for the invite door) and the click
hook is in, and only for a `screenshot.success` line whose file is a `.png` of up to 100
characters of `0-9 A-Z a-z _ . -`, a regular file (no link) in a folder named `screenshots`,
written in the last two minutes. A word carries a page-change click event with a random page
number from 2^30 up, which no chat does anything with; the click hook takes only the numbers
of the last 64 lines' words and the screen does nothing else with them.

A click writes `shot.json` (`<name>.tmp`, then renamed over it):

```json
{ "seq": 4, "act": "copy", "file": "2026-11-08_06.40.12.png", "at": 1762584012000 }
```

`seq` goes on from the highest in `shot.json` and `shot-done.json`; `act` is `copy` or
`friend` (`invite`, without `file`, is the menus' button above). The launcher answers `{"seq": 4, "ok": true}` in `shot-done.json` (at most 4 KiB, a
regular file, read for 30 seconds): after a copy the game says "Copied" in a grey line,
"That did not work" for `"ok": false` and "The launcher did not answer" with no answer in time. The
launcher checks the name itself and looks only in that installation's `screenshots`.

The line comes in through `ChatComponent.addMessage(Component)` (26.x:
`addClientSystemMessage`) and the click through `Screen.handleComponentClicked(Style)`
(1.21.11 and 26.x: `ChatScreen`'s), as Mixins in each band's `fenekskins.mixins.json`
(1.21.11's chat Mixin in `fenekskins.chat.mixins.json`, 26.x's in the guests' file) or as
agent hooks (`shot`, at the start of the method, and `clicked`, after each `getClickEvent()`);
an agent adds the words only once the class with the click hook will be rewritten too. 1.14 to
1.20.1 share one layer (`ShotLine` there), so it finds the translation's key and arguments by
type and makes the words from JSON through `Component.Serializer`; before 1.16 the screen takes
a click by component, so Fabric's Mixin has no click hook there and adds no words, while the
agent and Forge's coremod (`fenekskins-shot.js`, 1.14.4 to 1.16.4, through `DoorHooks`) hook
the `getClickEvent()` calls in `Screen` instead. 1.7.10 to 1.13.2 have their own `ShotLine`
for their chat classes (`mc-1.7.10`, `mc-1.8.9/forge/src/shot`, `mc-1.12.2/forge/src/shot` for
1.9.4 to 1.12.2, `mc-1.13.2`) and `ShotHooks`; on Forge a class transformer (`ShotTransformer`,
1.7.10 to 1.12.2) or a coremod (`fenekskins-shot.js`, 1.13.2) hooks `GuiNewChat`'s
`printChatMessage` and the click-event getters in `GuiScreen` (1.7.10: `GuiChat`, which `ShotHooks` loads at the first chat line, since the game loads it only when the chat is first opened), and
`ShotHooks.shot` adds words only when both classes were rewritten. 1.7.10 has no page-change
click event, so its words carry a command suggestion with the page number instead. Bands so
far: 1.7.10 to 26.x (Fabric from 1.16).

## The menu probe

"Find the culprit" starts the game again and again with a part of the mods turned off. With
`-Dfenekskins.probe=<instance>/runs/<run id>/probe`, `core/…/probe/Probe.java` watches,
from a daemon thread four times a second, what the game shows. Once the title screen (or,
from 1.20.2, the first-start accessibility screen) has stayed for 3 seconds with nothing
loading over it, it writes `menu` to `probe.part` beside the file, moves it in place and
ends the game with `Runtime.halt(0)`. Forge up to 1.12.2 throws from that call in a mod, so
its entry point gives `Probe.endWith` Forge's own `exitJava`. The probe takes only a path of exactly that form, in a real
folder (no link), where `probe` is missing or a regular file; anything else and the probe
stays off. The screen and the overlay (1.14 on; 26.x keeps both in the client's GUI) are
found by the types of the client's fields, which each game layer passes from
`FenekSkins.start`: a release where two fields have one type gives no answer, and the
launcher then asks the player whether the game opened. Agents start `FenekSkins` only
with the first skin, so they never probe: a game without a loader has no mods to search.

"Find the culprit in this world" opens a copy of the world that crashed through Quick
Play and adds `-Dfenekskins.probe.world=<seconds>` (10 to 1800, plain digits). Before 1.20,
which has no Quick Play, `-Dfenekskins.probe.open=<folder>` (small letters, digits and
dashes) has the mod open the copy itself once the menu has stayed (`SearchWorld`). The probe
then never answers for the menu: it reads the integrated server's tick count, which the
game layers pass through `Probe.world` before `Probe.start`, and once the
server has run that many seconds of ticks (20 a second) since it started, it writes `world`
the same way and ends the game. Ticks, not time, so a paused game does not count, and a new
server (a lower count) starts over. A layer that passes no ticks gives no answer.

## The touch controls' state (stage 4)

On a phone the launcher passes `-Dfenekskins.touch=<instance>/runs/<run id>/touch`
(the same rule for the path as the probe's). `core/…/touch/Touch.java` asks, five times a
second from a daemon thread, what the player could see for themselves and writes it as one
line of words in a fixed order, `water fly ride mob`, empty when none, only when the line
changes (through `touch.part`, moved in place). The game screen shows "Dive", "Down"
or "Dismount" by it, and a tap on a living thing under the crosshair hits it. Nothing else
about the player, the world or the server is read. Each game layer from 1.14 to 26.x gives
its own look in its own names from `FenekSkins.start` (1.14 to 1.20.1 find the
abilities by the field's type, as 1.17 turned the field into a method); a question that
fails on a release (a missing method) is asked no more and its word stays out. The look of
1.7.10 to 1.13.2 is one class for them all, `invite-legacy/…/TouchLook.java`. Agents start
`FenekSkins` with the first skin, which is the player's own as they join a world.

The same thread writes `slots` beside `touch` for the arrow in the menus: with a
container screen open, `"<width> <height> <x> <y> ..."`, the menus' size in their own units
and each active slot's top left corner (at most 400), else an empty line. The slots' places
in the picture are public (`Slot.x`, `Slot.y`); the picture's corner (`leftPos`, `topPos`)
is not, and its fields have other names in every release and loader and no fixed order on
Android, so `touch/Slots.java` finds it among the container screen's int fields by what
they hold: a picture size of at least 100 by 100, its top centred and its left centred or
moved by the recipe book (77). Two different fitting answers, or none, say nothing. The
layers from 1.16.5 to 26.x give the container, its class, the menus' size and the slots, and
`TouchLook` gives them for 1.7.10 to 1.13.2.

And it writes `menu`, where the open menu has something to press, so the phone's own
keys step aside only for a menu that reaches them: `"<width> <height> <step> <row> <row> …"`,
the menus' size, the distance between the points asked about (8, or more on a wide screen)
and for each row of points its bits, a hexadecimal digit for four, the leftmost the highest.
In the world the line is empty. `touch/Cover.java` asks the menu itself whether a button,
field or list row is at a point, through the game's two interfaces for such parts, which it
knows by the shape of their methods, so any mod's menu made of the game's parts is read with
no code for that mod. A mod's menu with fewer than three parts most likely draws the rest by
itself: it gets `"<width> <height> ?"`, and the phone's keys step aside to be safe.

## Build

Gradle runs on Java 25 (Fabric Loom and RetroFuturaGradle need it); the jars for 1.7.10
to 1.20.1 are built for Java 8 (with Java 8 and 17 toolchains), those for 1.20.2 to 1.21.1
with Java 17 (1.20.6's Forge jar 21), the later 1.21.x with Java 21 and 26.x with Java 25. Missing toolchains are downloaded.

```
./gradlew build
./gradlew -Ponly=mc-1.21.11,agents build   # just these folders (and the cores)
```

Every Forge release is downloaded and decompiled when its project is configured, before
any task runs; `-Ponly` skips the folders not named. The jars are
`**/build/libs/fenekskins-<loader>-<game versions>-<version>.jar`.

Modpacks pin old Fabric loaders, so the mixins are compiled against Mixin 0.16.5 whatever
loader a script names (`mod/build.gradle`): from 0.17 on a `@Redirect` keeps its `at` as a
list, and the MixinExtras inside Fabric Loader 0.15 to 0.19.2 stops the game on that. The
`jar` task refuses a jar with such a list.

## The newest test build

The Snapshot watch workflow compares `mc-snapshot/fabric/gradle.properties` with Mojang's
version list every day. When Mojang has a newer test build, or a release `builds.json`
does not name, it opens an issue named after that version and turns red. For a newer
test build it also opens the pull request `snapshot-watch/<id>` that does step 1, writes
the Gradle sums the new build needs, checks each against its repository and the game's
version json, and starts the mod's build on the branch. The pull request goes to the
security thread for its sums. Its build shows whether the code needs step 2. When Mojang releases the version the slot led to, the
slot holds that release (`snapshot_move.py <test build> <release>`) until the next test
build comes out, and then keeps it (below). By hand:

1. Put its id in the four `gradle.properties` of `mc-snapshot/` and
   `gametest/mc-snapshot/`, in `builds.json`, in the Game test's version list
   (`.github/workflows/gametest.yml`) and in the support table of raise
   `mod/VERSION` (`.github/gametest/snapshot_move.py` does all of it).
2. Build `-Ponly=mc-snapshot,gametest:mc-snapshot`. Where the game's code changed, the
   snapshot takes its own copy of a class in `mc-snapshot/common`, or shares a kept
   release's through `layer` (26.4-snapshot-8 on: `Textures`, for texture providers, and
   `Pieces`, for reading a chat line, in `mc-kept/26.4/common`).
   The game's jar needs no sum: Loom makes it on each runner, and
   `gradle/verification-metadata.xml` trusts it.
3. The pull request raises `mod/VERSION`; after the merge main releases it on its own.
   The nightly game test gives it to stable (or run the Game test by hand with promote).
   Then the Skins mod list workflow ("Pin it in the launcher",
   `.github/gametest/launcher_pin.py`) pushes `skins-pin/<version>`, which pins the
   launcher's `MOD_VERSION`, `BUILDS` and `JARS` to the stable list and renames the slot's
   id in the launcher's tests; a thread opens its pull request (the issue "Skins mod: pin
   <version> in the launcher" asks for it) and merges it when CI is green.

### Releases kept from the slot

When the slot moves on from a release (26.4 to 26.4.1-rc-1), the release keeps its jars:
`snapshot_move.py` makes `mc-kept/<release>/{fabric,agent}` and
`gametest/mc-kept/<release>/{fabric,agent}` from the slot's `gradle.properties`, moves the
slot's own code (`mc-snapshot/screen`, `mc-snapshot/common`) there, and lists the release's
builds in `builds.json` after the slot's. The slot then reads that code through `layer`
(`layer=mc-kept/26.4`) until the next test build needs a copy of its own: then put it back
in `mc-snapshot/` and drop `layer`. `settings.gradle` and the Game test find every folder
of `mc-kept` by themselves; each is built by mc-26.3's scripts, with Fabric and the agent,
and with NeoForge or Forge once the release has a `neoforge` or `forge` folder (its
`gradle.properties` names the loader's version, `band` and `neoforge_range` or
`forge_range`; 26.4 on), and its bot in `gametest/mc-kept/<release>/<loader>`.

## Releasing

`mod/VERSION` names the version. A pull request that changes the mod's code (anything in
`mod/` but `mod/gametest` and these notes) raises it, or the job "A new mod version"
fails. The push to main then makes the GitHub release `skins-mod-v<version>` and gives
it to the beta channel of the signed list on upd.lapi.sh ("Run workflow" with publish
does the same by hand); a green game test of that commit, nightly or by hand with
promote, gives it to stable
("Updates without a launcher update"). Launchers then take it
without an update of their own. The list names each jar's game versions from
`builds.json`, which must stay the launcher's `BUILDS` (`src-tauri/src/skins_mod.rs`; a
test compares them): a new build goes into both. Pinning the release into the launcher's
`JARS` table afterwards makes it the built-in fallback.

A release makes new jars only where the code changed: every other build keeps the newest
older release's jar, same name, bytes and inner version, carried into the new release
(`.github/gradle/carry_over.py`, amendment 2026-12-03). So a release mixes file
names (`fenekskins-forge-1.12.2-1.0.20.jar` beside `fenekskins-fabric-26.4-rc-1-1.0.24.jar`),
and a jar's version says when its code last changed. A build stays reproducible: no
timestamps, build ids or paths in a jar, or every release makes it anew.

Every CI build checks each Gradle plugin and library against
`gradle/verification-metadata.xml`, so a pull request that brings a new library (a new
test build's Mojang libraries too) fails until its sums are in. Run the Skins mod
workflow on the branch with "Gradle sums" `list`, check each sum against its origin (the
jars' SHA-1 against the game's version json, poms against Mojang's or Maven Central's
`.sha1`), add them and send the branch to the security thread.

To send launchers back to an older version, run the Skins mod list workflow with that
version and "rollback".

## Trying it in the game

Each loader project has a `runClient` task. These properties are optional:

- `-PskinsApi=http://127.0.0.1:8899`: another API address (system property
  `fenekskins.api`); plain `http` only for a loopback address.
- `-PdevNick=Tester`: the player's nick.
- `-PdevServer=127.0.0.1:25565`: join this server at once (an offline-mode server
  gives the player a non-Mojang UUID, so the mod applies). On 1.12.2 and older it becomes
  `--server` and `--port`.
- `-PdevWorld=<save>` (Forge 1.21.1 and 26.3): open this singleplayer world at once.

From 26.x the game opens its window through SDL. On a virtual display (Xvfb) set
`SDL_VIDEO_FORCE_EGL=1`: Xvfb's GLX has no sRGB visuals, which the game asks for.
Forge 26.3 in a dev run stops on a vanilla server (its own config is read before it is
loaded); join a Forge server instead.
