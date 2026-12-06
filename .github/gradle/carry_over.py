"""Carry over the skins mod's jars that a release did not change.

    python3 -I carry_over.py <new jars> <version> <older release>

<new jars> holds every jar this release built, each named `fenekskins-<build>-<version>.jar`.
<older release> holds the jars and SHA256SUMS of the newest release before it (empty when there
is none). A built jar that matches that release's jar of the same build, entry by entry, with
only its version in the loader's metadata changed, is replaced by that older jar: same file
name, same bytes, its own inner version. Players and the game test then see a new file only
where the code changed. The builds are reproducible (no timestamps or build ids in the jars),
so an unchanged build gives the same classes; anything else that differs makes the jar new.

Prints fixed words and counts only.
"""

import hashlib
import pathlib
import re
import shutil
import sys
import zipfile

VERSION = re.compile(r"^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}$")
JAR = re.compile(r"^(fenekskins-[a-z0-9.-]+)-([0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4})\.jar$")
# The files where a build writes its version, and nowhere else: the agents' manifest
# (Implementation-Version), Fabric's, Forge's and NeoForge's mod metadata.
VERSIONED = {
    "META-INF/MANIFEST.MF",
    "fabric.mod.json",
    "mcmod.info",
    "META-INF/mods.toml",
    "META-INF/neoforge.mods.toml",
}
MAX_JAR = 32 * 1024 * 1024
MAX_ENTRY = 32 * 1024 * 1024
MAX_ENTRIES = 20000


def build_and_version(name):
    """`(build, version)` of a jar's file name, or None."""
    match = JAR.match(name)
    return (match.group(1), match.group(2)) if match else None


def entries(path):
    """Every entry of a jar by name, directories left out; refuses junk and bombs."""
    if path.stat().st_size > MAX_JAR:
        raise ValueError(f"{path.name} is too large")
    out = {}
    with zipfile.ZipFile(path) as jar:
        infos = jar.infolist()
        if len(infos) > MAX_ENTRIES:
            raise ValueError(f"{path.name} has too many entries")
        for info in infos:
            if info.is_dir():
                continue
            if info.file_size > MAX_ENTRY or info.filename in out:
                raise ValueError(f"{path.name} has an entry that is too large or twice")
            out[info.filename] = jar.read(info)
    return out


def same_but_version(new, new_version, old, old_version):
    """Whether jar `new` is jar `old` with only the version in its metadata changed."""
    a, b = entries(new), entries(old)
    if a.keys() != b.keys():
        return False
    for name, data in a.items():
        if data == b[name]:
            continue
        if name not in VERSIONED:
            return False
        if data.count(new_version.encode()) != b[name].count(old_version.encode()):
            return False
        if data.replace(new_version.encode(), old_version.encode()) != b[name]:
            return False
    return True


def older_jars(folder):
    """The older release's jars by build, each checked against its SHA256SUMS."""
    sums_file = folder / "SHA256SUMS"
    if not sums_file.is_file():
        return {}
    jars = {}
    for line in sums_file.read_text().splitlines():
        sum_name = line.split(None, 1)
        if len(sum_name) != 2:
            continue
        sha, name = sum_name[0].lower(), sum_name[1].strip().lstrip("*")
        parsed = build_and_version(name)
        if parsed is None:
            raise ValueError("the older release's SHA256SUMS names a file that is not ours")
        path = folder / name
        if hashlib.sha256(path.read_bytes()).hexdigest() != sha:
            raise ValueError(f"{name} does not match the older release's SHA256SUMS")
        if parsed[0] in jars:
            raise ValueError(f"two jars for {parsed[0]} in the older release")
        jars[parsed[0]] = (path, parsed[1])
    return jars


def carry_over(new_folder, version, old_folder):
    """Replaces each unchanged jar of `new_folder` with its older one; `(built, carried)`."""
    if not VERSION.match(version):
        raise ValueError("not a mod version")
    older = older_jars(old_folder)
    built = carried = 0
    for path in sorted(new_folder.glob("*.jar")):
        parsed = build_and_version(path.name)
        if parsed is None or parsed[1] != version:
            raise ValueError(f"{path.name} is not a jar of {version}")
        old = older.get(parsed[0])
        if old is not None and old[1] != version and same_but_version(path, version, *old):
            shutil.copyfile(old[0], new_folder / old[0].name)
            path.unlink()
            carried += 1
        else:
            built += 1
    return built, carried


def main(argv):
    if len(argv) != 4:
        print("usage: carry_over.py <new jars> <version> <older release>")
        return 2
    built, carried = carry_over(pathlib.Path(argv[1]), argv[2], pathlib.Path(argv[3]))
    print(f"jars changed in this release: {built}, carried over unchanged: {carried}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
