"""Tests of skins-mod-check.py: python3 -I -m unittest discover -s .github -p 'test_*.py'"""

import hashlib
import importlib.util
import json
import pathlib
import shutil
import sys
import tempfile
import unittest
import zipfile

here = pathlib.Path(__file__).resolve().parent
# In the public repository carry_over.py is in .github/gradle beside this file; in the
# development one this file is under publish/root/.
for folder in (here / "gradle", here.parents[2] / ".github" / "gradle"):
    if (folder / "carry_over.py").is_file():
        sys.path.insert(0, str(folder))
spec = importlib.util.spec_from_file_location("skins_mod_check", here / "skins-mod-check.py")
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


def jar(path, version, code=b"class"):
    with zipfile.ZipFile(path, "w") as out:
        out.writestr("META-INF/mods.toml", f'version="{version}"\n'.encode())
        out.writestr("to/fenek/A.class", code)


class SkinsModCheck(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = pathlib.Path(self.tmp.name)
        self.built, self.served, self.down = root / "built", root / "served", root / "down"
        for folder in (self.built, self.served, self.down):
            folder.mkdir()
        self.list = root / "list.json"

    def tearDown(self):
        self.tmp.cleanup()

    def write_list(self, version, names, sha=None):
        jars = []
        for name in names:
            data = (self.served / name).read_bytes()
            jars.append(
                {
                    "file": name,
                    "sha256": sha or hashlib.sha256(data).hexdigest(),
                    "size": len(data),
                }
            )
        self.list.write_text(json.dumps({"version": version, "jars": jars}))

    def fetch(self, file, release, size, folder):
        self.assertEqual(check.carry_over.build_and_version(file)[1], release)
        shutil.copyfile(self.served / file, folder / file)
        return folder / file

    def run_check(self):
        return check.check(self.built, self.list, self.down, fetch=self.fetch)

    def test_the_launchers_pins_are_read(self):
        source = next(
            root / "src-tauri" / "src" / "skins_mod.rs"
            for root in (here.parent, here.parents[2])
            if (root / "src-tauri").is_dir()
        )
        pins = check.pinned(source)
        self.assertEqual(pins[0][0], "fenekskins-frames")
        self.assertTrue(any(build.startswith("fenekskins-labymod-") for build, *_ in pins))
        for build, file, sha, size in pins:
            self.assertTrue(file.startswith(build + "-") and len(sha) == 64 and size > 0)

    def test_a_pinned_jar_is_checked_too(self):
        jar(self.built / "fenekskins-frames-1.0.28.jar", "1.0.28")
        jar(self.served / "fenekskins-frames-1.0.10.jar", "1.0.10")
        jar(self.built / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28")
        shutil.copyfile(
            self.built / "fenekskins-forge-1.12.2-1.0.28.jar",
            self.served / "fenekskins-forge-1.12.2-1.0.28.jar",
        )
        self.write_list("1.0.28", ["fenekskins-forge-1.12.2-1.0.28.jar"])
        data = (self.served / "fenekskins-frames-1.0.10.jar").read_bytes()
        pinned = [("fenekskins-frames", "fenekskins-frames-1.0.10.jar", hashlib.sha256(data).hexdigest(), len(data))]
        self.assertEqual(check.check(self.built, self.list, self.down, pinned, fetch=self.fetch), (1, 1, 0, []))

    def test_an_older_pinned_jar_the_list_replaces_is_only_a_fallback(self):
        new, old = "fenekskins-labymod-1.21.4-1.0.11.jar", "fenekskins-labymod-1.21.4-1.0.10.jar"
        jar(self.built / new, "1.0.11", b"new")
        shutil.copyfile(self.built / new, self.served / new)
        jar(self.served / old, "1.0.10", b"old")
        self.write_list("1.0.11", [new])
        data = (self.served / old).read_bytes()
        pin = ("fenekskins-labymod-1.21.4", old, hashlib.sha256(data).hexdigest(), len(data))
        self.assertEqual(check.check(self.built, self.list, self.down, [pin], fetch=self.fetch), (1, 0, 1, []))
        # Its download must still be the pinned file.
        bad = (*pin[:2], "0" * 64, pin[3])
        *_, problems = check.check(self.built, self.list, self.down, [bad], fetch=self.fetch)
        self.assertEqual(problems, [f"{old}: the download does not match the list"])
        # A pin of this very version is no fallback: other bytes fail.
        jar(self.served / new, "1.0.11", b"other")
        data = (self.served / new).read_bytes()
        same = (pin[0], new, hashlib.sha256(data).hexdigest(), len(data))
        *_, problems = check.check(self.built, self.list, self.down, [same], fetch=self.fetch)
        self.assertIn(f"{new}: differs from the jar built here", problems)

    def test_a_pin_newer_than_the_lists_carried_jar_is_no_fallback(self):
        # The list of 1.0.12 carries the jar of 1.0.10; a pin of 1.0.11 is newer than what
        # players get from the list, so it is compared, not passed as a fallback.
        built, carried = "fenekskins-labymod-1.21.4-1.0.12.jar", "fenekskins-labymod-1.21.4-1.0.10.jar"
        pinned = "fenekskins-labymod-1.21.4-1.0.11.jar"
        jar(self.built / built, "1.0.12", b"code")
        jar(self.served / carried, "1.0.10", b"code")
        jar(self.served / pinned, "1.0.11", b"other")
        self.write_list("1.0.12", [carried])
        data = (self.served / pinned).read_bytes()
        pin = ("fenekskins-labymod-1.21.4", pinned, hashlib.sha256(data).hexdigest(), len(data))
        self.assertEqual(
            check.check(self.built, self.list, self.down, [pin], fetch=self.fetch),
            (0, 1, 0, [f"{pinned}: differs from the jar built here"]),
        )

    def test_a_pinned_jar_newer_than_the_tag_is_no_fallback(self):
        new, newer = "fenekskins-labymod-1.21.4-1.0.9.jar", "fenekskins-labymod-1.21.4-1.0.10.jar"
        jar(self.built / new, "1.0.9", b"new")
        shutil.copyfile(self.built / new, self.served / new)
        jar(self.served / newer, "1.0.10", b"newer")
        self.write_list("1.0.9", [new])
        data = (self.served / newer).read_bytes()
        pin = ("fenekskins-labymod-1.21.4", newer, hashlib.sha256(data).hexdigest(), len(data))
        self.assertEqual(
            check.check(self.built, self.list, self.down, [pin], fetch=self.fetch),
            (1, 0, 0, [f"{newer}: differs from the jar built here"]),
        )

    def test_the_same_and_carried_jars_pass(self):
        jar(self.built / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28")
        jar(self.built / "fenekskins-fabric-26.3-1.0.28.jar", "1.0.28", code=b"new")
        shutil.copyfile(
            self.built / "fenekskins-fabric-26.3-1.0.28.jar",
            self.served / "fenekskins-fabric-26.3-1.0.28.jar",
        )
        jar(self.served / "fenekskins-forge-1.12.2-1.0.20.jar", "1.0.20")
        self.write_list(
            "1.0.28", ["fenekskins-fabric-26.3-1.0.28.jar", "fenekskins-forge-1.12.2-1.0.20.jar"]
        )
        self.assertEqual(self.run_check(), (1, 1, 0, []))

    def test_a_jar_with_other_code_fails(self):
        jar(self.built / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28")
        jar(self.served / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28", code=b"other")
        self.write_list("1.0.28", ["fenekskins-forge-1.12.2-1.0.28.jar"])
        self.assertEqual(
            self.run_check(),
            (0, 0, 0, ["fenekskins-forge-1.12.2-1.0.28.jar: differs from the jar built here"]),
        )

    def test_an_older_jar_with_other_code_fails(self):
        jar(self.built / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28")
        jar(self.served / "fenekskins-forge-1.12.2-1.0.20.jar", "1.0.20", code=b"other")
        self.write_list("1.0.28", ["fenekskins-forge-1.12.2-1.0.20.jar"])
        self.assertEqual(self.run_check()[3], ["fenekskins-forge-1.12.2-1.0.20.jar: differs from the jar built here"])

    def test_a_download_that_is_not_the_lists_fails(self):
        jar(self.built / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28")
        shutil.copyfile(
            self.built / "fenekskins-forge-1.12.2-1.0.28.jar",
            self.served / "fenekskins-forge-1.12.2-1.0.28.jar",
        )
        self.write_list("1.0.28", ["fenekskins-forge-1.12.2-1.0.28.jar"], sha="0" * 64)
        self.assertEqual(
            self.run_check()[3], ["fenekskins-forge-1.12.2-1.0.28.jar: the download does not match the list"]
        )

    def test_jars_missing_on_either_side_fail(self):
        jar(self.built / "fenekskins-agent-1.8.9-1.0.28.jar", "1.0.28")
        jar(self.served / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28")
        self.write_list("1.0.28", ["fenekskins-forge-1.12.2-1.0.28.jar"])
        self.assertEqual(
            self.run_check()[3],
            [
                "fenekskins-forge-1.12.2-1.0.28.jar: not built here",
                "fenekskins-agent-1.8.9-1.0.28.jar: built here, not in the list",
            ],
        )

    def test_a_built_jar_of_another_version_is_refused(self):
        jar(self.built / "fenekskins-forge-1.12.2-1.0.27.jar", "1.0.27")
        jar(self.served / "fenekskins-forge-1.12.2-1.0.28.jar", "1.0.28")
        self.write_list("1.0.28", ["fenekskins-forge-1.12.2-1.0.28.jar"])
        with self.assertRaises(ValueError):
            self.run_check()

    def test_a_list_with_junk_is_refused(self):
        for junk in (
            {"version": "1.0.28", "jars": [{"file": "../x.jar", "sha256": "0" * 64, "size": 1}]},
            {"version": "1.0.28", "jars": [{"file": "fenekskins-a-1.0.28.jar", "sha256": "x", "size": 1}]},
            {"version": "1.0.28", "jars": [{"file": "fenekskins-a-1.0.28.jar", "sha256": "0" * 64, "size": -1}]},
            {"version": "../1", "jars": []},
            {"version": "1.0.28", "jars": []},
        ):
            self.list.write_text(json.dumps(junk))
            with self.assertRaises(ValueError):
                check.read_list(self.list)


if __name__ == "__main__":
    unittest.main()
