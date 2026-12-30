"""The text of a version's release, for people and for search engines: what is new
(release-notes/<version>.json, the same words the launcher and the site show), which file
fits which device and how to check a download.

Usage: python3 -I release-notes.py <release-notes folder> <version> <true|false: Mac builds>
"""

import json
import pathlib
import re
import sys

ABOUT = (
    "Fenek Launcher is a free, open-source Minecraft: Java Edition launcher with mods and "
    "modpacks for Windows, macOS, Linux and Android."
)
# (device, file of the version, whether it is a Mac's)
FILES = [
    ("Windows PC", "Fenek-Launcher_{v}_Windows-x64.exe", False),
    ("Windows PC with an ARM processor", "Fenek-Launcher_{v}_Windows-ARM.exe", False),
    ("Mac with Apple silicon (M1 or newer)", "Fenek-Launcher_{v}_aarch64.dmg", True),
    ("Mac with an Intel processor", "Fenek-Launcher_{v}_x64.dmg", True),
    ("Ubuntu, Debian or Linux Mint", "Fenek-Launcher_{v}_amd64.deb", False),
    ("Other Linux systems and Steam Deck", "Fenek-Launcher_{v}_amd64.AppImage", False),
    ("64-bit phone or tablet with Android 8 or newer", "Fenek-Launcher_{v}_Android.apk", False),
]
NO_MAC = (
    "This version is an urgent fix without Mac builds: Macs stay on the version before and "
    "get the fix with the next one."
)
CHECK = (
    "Download Fenek Launcher from [fenek.to](https://fenek.to/download/). The files here are "
    "for comparing: the Linux ones are the site's own, byte for byte; the Mac's, the Windows "
    "ones and the phone's carry the developers' signature, and [VERIFY.md]"
    "(https://github.com/fenekdeploy/launcher/blob/v{v}/VERIFY.md) shows how to compare them "
    "with their unsigned builds (the ones named unsigned). SHA256SUMS lists the site's files. "
    "Antivirus reports are at [fenek.to/safe](https://fenek.to/safe/)."
)


def news(folder, version):
    """The version's English notes, or None for a version without them (a test build)."""
    path = pathlib.Path(folder) / f"{version}.json"
    if not path.is_file():
        return None
    text = json.loads(path.read_text(encoding="utf-8")).get("en")
    if not isinstance(text, str) or not text.strip():
        raise ValueError(f"{path.name} has no English notes")
    return " ".join(text.split())


def body(folder, version, mac):
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?", version):
        raise ValueError("not a version")
    out = [ABOUT]
    text = news(folder, version)
    if text:
        out += [f"## What's new in Fenek Launcher {version}", text]
    if not mac:
        out.append(NO_MAC)
    rows = [f"| {who} | `{name.format(v=version)}` |" for who, name, macs in FILES if mac or not macs]
    out += [
        "## Which file do I need?",
        "\n".join(["| Your device | File |", "| --- | --- |", *rows]),
        "## How to check your download",
        CHECK.format(v=version),
        "[All versions](https://fenek.to/changelog/) · [Help](https://fenek.to/help/)",
    ]
    return "\n\n".join(out) + "\n"


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[3] not in ("true", "false"):
        sys.exit("usage: release-notes.py <folder> <version> <true|false>")
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stdout.write(body(sys.argv[1], sys.argv[2], sys.argv[3] == "true"))
