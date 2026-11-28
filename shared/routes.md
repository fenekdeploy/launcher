# The ways to our servers

Cloudflare is the first way to every service. An edge is another way: a machine of our
own with a short id (`eu`, `cn`). `routes.json` lists the edges; the launcher builds
their names itself and measures which way works best for the player.

## routes.json

```json
{
  "edges": [
    {
      "id": "eu",
      "label": "europe",
      "services": [
        "crash",
        "mirror",
        "upd",
        "oauth",
        "friends",
        "skins",
        "mods",
        "feed",
        "worlds",
        "servers",
        "reviews",
        "stats",
        "earn",
        "monitor"
      ]
    }
  ]
}
```

- `id`: 2 to 8 small letters, never a name `lapi.sh` already uses (`relay`, `cache`,
  `www`, `dev`, `admin`, `edge` or a service). It is never a country.
- `label`: 2 to 16 small letters, the key of the edge's name in Settings
  (`europe` is "Europe", `asia` is "Asia"). A label the launcher does not know shows
  the id.
- `services`: the services the edge passes, each one once, from the 14 above. `admin`
  is never on an edge.

At most 16 edges, each id once. The launcher builds, for an edge `eu`:

- `https://<service>.eu.lapi.sh` for each of its services;
- `https://cache.eu.lapi.sh/<host>/<path>` for a file whose hash or signature it knows
  from somewhere it trusts. `<host>` is a service's `<service>.lapi.sh` or the catalog's
  `files-mods.lapi.sh`, which every edge's cache keeps without the edge passing it as a
  service (no field in the list). It checks the file before using it and, if it does not
  match, drops it and takes the file from its first address.

## The signed copy

The launcher is built with this file. A newer copy is signed in CI with the update key
(«Routes» workflow) and served at `https://upd.lapi.sh/v1/routes.json`, through any way
that works:

```json
{ "list": "<the list's JSON text>", "signature": "<base64 of a minisign signature>" }
```

The list adds three fields to this file: `"kind": "routes"`, `"serial"` (the signing
time in seconds) and `"expires"` (120 days later). The signature's trusted comment holds
`kind:routes` and `serial:<serial>`. The launcher takes a signed copy only when the
signature verifies with the update key, the comment names the same kind and serial, its
serial is higher than the one it has, and it has not expired; otherwise the copy it was
built with. The workflow signs again on the 1st of every month. At most 16 KB.

## The probe

`https://upd.lapi.sh/probe/256k.bin`, and the same path on every way
(`upd.<id>.lapi.sh`, `cache.<id>.lapi.sh/upd.lapi.sh/probe/256k.bin`): 262 144 bytes,
block `i` (from 0 to 8191) being the SHA-256 of `probe` followed by `i` as 8 bytes
little-endian. Its SHA-256 is
`664951b921353ccc2e5ec8f58c07a564334e2ca88daae9febafe81591e330102`.
