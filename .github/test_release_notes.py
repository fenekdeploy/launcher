"""Tests of release-notes.py: python3 -I -m unittest discover -s .github -p 'test_*.py'"""

import importlib.util
import json
import pathlib
import tempfile
import unittest

here = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("release_notes", here / "release-notes.py")
notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notes)


class ReleaseNotes(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = pathlib.Path(folder.name)

    def write(self, version, value):
        (self.folder / f"{version}.json").write_text(json.dumps(value), encoding="utf-8")

    def test_says_what_is_new_and_names_the_files(self):
        self.write("9.8.7", {"en": "Faster downloads.\nFixed a crash."})
        text = notes.body(self.folder, "9.8.7", True)
        self.assertIn("## What's new in Fenek Launcher 9.8.7\n\nFaster downloads. Fixed a crash.\n", text)
        self.assertIn("`Fenek-Launcher_9.8.7_aarch64.dmg`", text)
        self.assertNotIn("urgent fix", text)
        self.assertNotIn("{v}", text)

    def test_a_version_without_the_mac_names_no_mac_file(self):
        self.write("9.8.7", {"en": "Fixed a crash."})
        text = notes.body(self.folder, "9.8.7", False)
        self.assertIn("urgent fix without Mac builds", text)
        self.assertNotIn(".dmg", text)

    def test_a_test_version_has_no_notes(self):
        self.assertNotIn("What's new", notes.body(self.folder, "9.8.7-beta", True))

    def test_refuses_empty_notes_and_a_strange_version(self):
        self.write("9.8.7", {"en": " "})
        for version in ("9.8.7", "../9.8.7", "9.8"):
            with self.assertRaises(ValueError):
                notes.body(self.folder, version, True)


if __name__ == "__main__":
    unittest.main()
