# Release notes

One file per version, `<version>.json`, read by the Package workflow into the
update and by the site build into `/{lang}/changelog/` and
`/{lang}/changelog.xml`; the launcher and site show the text in the player's
language, the `en` text otherwise.

```json
{
  "en": "Faster downloads. Fixed the crash after a Forge install.",
  "<tag>": "<the same in another language>"
}
```

## Versions without the Mac (`without-mac.json`)

`without-mac.json` lists the versions released as an urgent fix without Mac packages
(`["1.2.8"]`), so a fix for the other systems does not wait for the Mac's build. Macs
stay on the version before. The release's own pull request adds the version;
a version that is not in the list
always has its Mac packages.

## Changelog screenshots (`shots.json`)

`shots.json` maps each released version to a screenshot key from
`site/src/shots.tsx` (shown above the release notes on `/{lang}/changelog/`,
automatically switching between light/dark themes and locales):

```json
{
  "1.0.4": "editor"
}
```

`node scripts/version.mjs --check` (run in Frontend CI) fails if a release
version is missing either `release-notes/<version>.json` or its entry in
`release-notes/shots.json`.
