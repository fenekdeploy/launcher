#!/usr/bin/env bash
# The release build's public settings (build/release.env, written by the export of each
# version: the Microsoft sign-in's client ID, the update key's public half and the
# Discord application; every launcher carries them) into the job's environment. The
# Google Drive sign-in's Desktop app is not in the file: secret scanning refuses its
# client secret in a push, so the build takes it from the repository's secrets. A bound over 255 in a pattern is refused by the bash of Windows and macOS,
# so the key's length is checked on its own. Without the file the launcher builds with none: no sign-in, no updates.
set -euo pipefail

# The Google Drive sign-in's values, set by the job from the secrets: a mistyped one fails
# the build instead of shipping a broken sign-in. Blank: no Google Drive.
id="${LAUNCHER_GOOGLE_CLIENT_ID:-}"
secret="${LAUNCHER_GOOGLE_CLIENT_SECRET:-}"
[[ -z "$id" || "$id" =~ ^[0-9]{1,30}-[a-z0-9]{1,64}\.apps\.googleusercontent\.com$ ]] ||
  { echo "build/settings.sh: LAUNCHER_GOOGLE_CLIENT_ID is not a Google client ID" >&2; exit 1; }
[[ -z "$secret" || "$secret" =~ ^[A-Za-z0-9_-]{8,128}$ ]] ||
  { echo "build/settings.sh: LAUNCHER_GOOGLE_CLIENT_SECRET is not a Google client secret" >&2; exit 1; }
if [ -n "$id" ] && [ -n "$secret" ]; then echo "Google Drive set."; elif [ -n "$id$secret" ]; then
  echo "build/settings.sh: only one of the Google Drive values is set" >&2
  exit 1
fi

file=build/release.env
[ -f "$file" ] || { echo "No $file: building without the release settings."; exit 0; }
while IFS= read -r line; do
  case "$line" in
    '' | '#'*) continue ;;
  esac
  if [[ "$line" =~ ^LAUNCHER_MSA_CLIENT_ID=([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})?$ ]] ||
    { [[ "$line" =~ ^LAUNCHER_UPDATE_PUBKEY=([A-Za-z0-9+/]{40,}={0,2})?$ ]] && [ "${#line}" -le 425 ]; } ||
    [[ "$line" =~ ^LAUNCHER_DISCORD_APP_ID=([0-9]{17,20})?$ ]]; then
    echo "$line" >> "${GITHUB_ENV:?run it in a GitHub Actions job}"
    echo "${line%%=*} set."
  else
    echo "build/settings.sh: $file has a line of another shape" >&2
    exit 1
  fi
done < "$file"
