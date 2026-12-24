"""Check that the skins mod's jars players download are the ones built here.

    python3 -I .github/skins-mod-check.py <jars built here> <list.json> <skins_mod.rs> <downloads>

<list.json> is the signed list the launcher reads (mod/skins-mod-list.json, its signature
checked before this runs): the mod's version and, for each build, the file, its SHA-256
and size. Each file is downloaded from the update server into <downloads> and checked
against the list, then compared with the jar of the same build made here from this tag's
mod/ code:

- the same bytes: the jar players get is this build;
- the same but for the version: a release keeps the jar of an older release when only the
  version in the loader's metadata would change (.github/gradle/carry_over.py), so the
  file players get carries the older version and is otherwise this build, entry by entry.

The frame counter (fenekskins-frames) is in no list: the launcher pins its file, SHA-256
and size in src-tauri/src/skins_mod.rs (`FRAMES`), and it is checked the same way. So is
the LabyMod jar it pins (the `Target::LabyMod` rows of `JARS`). When the list's jar of that
build is newer than the pin, players get the list's, which is compared; the older pinned one
is a fallback made from an older tag's code, so only its download is checked against the
pin. Older is judged against the list's jar of that build, which may itself be carried from
an older release, not against the list's version.

Anything else, a jar missing on either side, or a download that does not match the list
fails. Prints jar names, fixed words and counts only.
"""

import hashlib
import json
import pathlib
import re
import sys
import urllib.request

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "gradle"))
import carry_over  # noqa: E402

SERVER = "https://upd.lapi.sh/skins-mod/"
MAX_JARS = 400
MAX_LIST = 1024 * 1024


def read_list(path):
    """`(version, [(build, file, sha256, size)])` of the list, refusing anything odd."""
    if path.stat().st_size > MAX_LIST:
        raise ValueError("the list is too large")
    data = json.loads(path.read_text())
    version = data.get("version")
    if not isinstance(version, str) or not carry_over.VERSION.match(version):
        raise ValueError("the list has no mod version")
    jars = data.get("jars")
    if not isinstance(jars, list) or not 0 < len(jars) <= MAX_JARS:
        raise ValueError("the list has no jars")
    out, builds = [], set()
    for jar in jars:
        file, sha, size = jar.get("file"), jar.get("sha256"), jar.get("size")
        parsed = carry_over.build_and_version(file) if isinstance(file, str) else None
        if (
            parsed is None
            or not isinstance(sha, str)
            or not re.fullmatch(r"[0-9a-f]{64}", sha)
            or not isinstance(size, int)
            or not 0 < size <= carry_over.MAX_JAR
        ):
            raise ValueError("the list has a jar that is not well formed")
        if parsed[0] in builds:
            raise ValueError(f"two jars for {parsed[0]} in the list")
        builds.add(parsed[0])
        out.append((parsed[0], file, sha, size))
    return version, out


def pinned(source):
    """`[(build, file, sha256, size)]` the launcher pins: the frame counter and LabyMod's jar."""
    text = source.read_text()
    found = re.findall(
        r'pub const FRAMES: Jar = Jar \{[^}]*?file: "([^"]+)",\s*sha256: "([0-9a-f]{64})",\s*size: ([0-9]{1,9}),',
        text,
    )
    if len(found) != 1:
        raise ValueError("the launcher pins no frame counter")
    labymod = re.findall(
        r'target: Target::LabyMod,\s*file: "([^"]+)",\s*sha256: "([0-9a-f]{64})",\s*size: ([0-9]{1,9}),',
        text,
    )
    if not labymod:
        raise ValueError("the launcher pins no LabyMod jar")
    found += labymod
    out = []
    for file, sha, size in found:
        parsed = carry_over.build_and_version(file)
        if parsed is None:
            raise ValueError("the launcher pins a jar that is not well formed")
        out.append((parsed[0], file, sha, int(size)))
    return out


def download(file, release, size, folder):
    """The file from the update server's folder of its release, at most `size` bytes."""
    path = folder / file
    # The server's edge refuses Python's default client name.
    request = urllib.request.Request(
        f"{SERVER}{release}/{file}", headers={"User-Agent": "fenek-skins-mod-check"}
    )
    with urllib.request.urlopen(request, timeout=60) as answer:
        data = answer.read(size + 1)
    if len(data) != size:
        raise ValueError(f"{file}: the download is not the list's size")
    path.write_bytes(data)
    return path


def older(release, version):
    """Whether mod version `release` came before `version`."""
    return [int(part) for part in release.split(".")] < [int(part) for part in version.split(".")]


def check(built_folder, list_path, download_folder, pinned=(), fetch=download):
    """`(same, same_but_version, fallbacks, problems)`, each problem a line to print."""
    version, jars = read_list(list_path)
    # Each build's release in the list: a carried jar keeps an older one.
    in_list = {jar[0]: carry_over.build_and_version(jar[1])[1] for jar in jars}
    jars += list(pinned)
    built = {}
    for path in sorted(built_folder.glob("*.jar")):
        parsed = carry_over.build_and_version(path.name)
        if parsed is None or parsed[1] != version:
            raise ValueError(f"{path.name} is not a jar of {version}")
        built[parsed[0]] = path
    if len(built) > MAX_JARS:
        raise ValueError("too many jars built")
    same = same_but_version = fallbacks = 0
    problems = []
    listed = set()
    for build, file, sha, size in jars:
        fallback = build in listed and build in in_list
        listed.add(build)
        release = carry_over.build_and_version(file)[1]
        ours = built.get(build)
        if ours is None:
            problems.append(f"{file}: not built here")
            continue
        served = fetch(file, release, size, download_folder)
        if hashlib.sha256(served.read_bytes()).hexdigest() != sha:
            problems.append(f"{file}: the download does not match the list")
        elif fallback and older(release, in_list[build]):
            fallbacks += 1
        elif served.read_bytes() == ours.read_bytes():
            same += 1
        elif release != version and carry_over.same_but_version(ours, version, served, release):
            same_but_version += 1
        else:
            problems.append(f"{file}: differs from the jar built here")
    for build in sorted(set(built) - listed):
        problems.append(f"{built[build].name}: built here, not in the list")
    return same, same_but_version, fallbacks, problems


def main(argv):
    if len(argv) != 5:
        print("usage: skins-mod-check.py <jars built here> <list.json> <skins_mod.rs> <downloads>")
        return 2
    folder = pathlib.Path(argv[4])
    folder.mkdir(parents=True, exist_ok=True)
    pinned_jars = pinned(pathlib.Path(argv[3]))
    same, same_but_version, fallbacks, problems = check(
        pathlib.Path(argv[1]), pathlib.Path(argv[2]), folder, pinned_jars
    )
    for line in problems:
        print(line)
    print(
        f"the same bytes: {same}, the same but an older version: {same_but_version}, "
        f"older built-in jars checked by their sum only: {fallbacks}, problems: {len(problems)}"
    )
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
