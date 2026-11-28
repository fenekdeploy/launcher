# A server's builds

A server in the catalog whose ownership was proved may give players up to
four builds of mods: a pack from our mods catalog or the code of a shared pack. The
monitor service keeps them; the launcher installs one and joins the server, and the
site's page `/{lang}/play/<number>` shows them. Limits are in `server-builds.json`.

## In the catalog

`GET /v1/listings` gives each server `"buildCount": <count>` (0 for none).

`GET /v1/listings/<number>` adds `builds` (an empty list for none) and, when there
are builds, `join`:

```json
"builds": [
  {
    "n": 1,
    "name": "Full",
    "kind": "pack",
    "source": "fabulously-optimized",
    "version": null,
    "game": "1.21.1",
    "loader": "neoforge",
    "weak": false,
    "main": true,
    "picture": "<sha-256>"
  }
],
"join": { "now": true, "check": true, "banned": ["freecam", "wurst"] }
```

- `n` is the build's number, 1 to 4, kept while the build lives: links name a build
  by it (`fenek://play/<number>/<n>`). Builds come in the order of `n`.
- `name`: 1 to 24 characters, checked by a moderator.
- `kind` and `source`: `pack` with a project of our mods catalog (its slug or ID,
  `GET mods.lapi.sh/v1/projects/<source>`), or `code` with a share code of eight
  symbols (`GET mods.lapi.sh/v1/shares/<code>`), which leads to the newest share of
  that pack.
- `version`: null for the newest version of the pack, or our ID of one version (a
  UUID) the server stays on.
- `game` and `loader`: the Minecraft version and loader the owner gave; the same for
  every build of a server. The launcher checks them against the pack before it
  installs and refuses a pack that differs.
- `weak`: a build for computers with little memory; the launcher advises it there.
- `main`: the build used when a link names none. Exactly one, else the first.
- `picture`: a square PNG (`GET /v1/icons/<sha>.png`, 128×128) a moderator
  accepted, or null; the launcher then shows the pack's own icon.

`join` holds the server's rules for all its builds:

- `now`: after the download the game goes straight onto the server.
- `check`: the service compares the mods a Forge or NeoForge server lists in its
  ping with the build (stage 5). With it on and a build on Forge or
  NeoForge, the service asks the server for its list once a day after the hourly
  ping, through a relay (`POST /probe/v1/mods`, `mc_status::forge`), and shows its
  owners `serverMods` in `/v1/mine`: `{at, mods: [{id, version}] | null,
truncated}`. `version` is empty for a mod the server needs alone; `mods` is
  null when the server lists none in a shape we know (Fabric, Quilt, vanilla).
  The build's side is `modIds` of the build's version in the mods catalog
  (`GET /v1/versions/{id}/pack`); without it there is nothing to compare.
- `banned`: projects of our catalog the launcher does not turn on in this server's
  installation (at most 50). Not an anti-cheat, and the launcher says so.

A link, a shortcut or the site never carries an address, a version, mods or game
arguments: only the server's number and a build's `n`, and the rest comes from here.

## Owners

Owners and helpers of a server that is proved theirs write, with a launcher account,
on the server's own paths (no new paths for nginx):

- `PATCH /v1/listings/<number>` with `{"builds": [...], "join": {...}}` (either or
  both, beside the server's other fields): the whole set. A build is
  `{n, name, kind, source, version, game, loader, weak, main}`; a code may be typed
  with dashes and in any case. A new build, or another name, source, game version
  or loader, waits on a moderator while the build as it was stays; the version,
  `weak` and `main` change at once, as do the rules. A server not shown yet takes
  its builds whole, and a moderator looks at it with them. The answer's `waiting`
  names what waits: `build<n>` beside `name`, `text`. A refusal names the field
  (`n`, `name`, `kind`, `source`, `version`, `game`, `loader`, `main`, `builds`,
  `banned`), or `not_verified`.
- `PUT /v1/listings/<number>/banner` with `{"build": <n>, "data": "<base64>"}` (a
  PNG or JPEG of at least 64×64, cut to a square) or `{"build": <n>, "data": null}`:
  a build's picture. It waits on a moderator (with the build, when the build waits
  too); taking it off does not. Answers `{"waiting": true|false}`.
- `GET /v1/mine` gives each server `builds` as the owners last wrote them, each with
  `waiting` (true while a moderator has not looked), `picture` (the one players see)
  and `pictureWaiting` (the SHA-256 of one waiting, or null), and `join`.

Moderators see `builds`, `join` and the changes `build<n>` (the build as JSON) and
`picture<n>` (a SHA-256) in the owner's panel, and take a build's picture off with
`picture<n>`.
