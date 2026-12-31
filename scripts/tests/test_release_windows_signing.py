"""The packages that come back signed differ only where they were signed."""
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ElementTree
import zipfile

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
spec = importlib.util.spec_from_file_location("record_signed_windows", SCRIPTS / "record-signed-windows.py")
signing = importlib.util.module_from_spec(spec)
spec.loader.exec_module(signing)

NAMES = ("Chilpa-1.2.3-windows-x86_64.msi", "Chilpa-1.2.3-windows-x86_64.zip")


class SignedWindowsTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.files = {name: b"program" for name in signing.SIGNED} | {"Chilpa/Qt6Core.dll": b"library"}
        self.packages("unsigned", self.files, b"installer")
        (self.root / "unsigned/MANIFEST-windows-x86_64.json").write_text(
            json.dumps(dict(version="1.2.3", source_commit="abc123", signing="none", packaged_binary_sha256="old")))
        self.signed = self.files | {name: b"program, signed" for name in signing.SIGNED}

    def packages(self, folder, files, installer):
        folder = self.root / folder
        folder.mkdir()
        (folder / NAMES[0]).write_bytes(installer)
        with zipfile.ZipFile(folder / NAMES[1], "w") as archive:
            for name, data in files.items():
                archive.writestr(name, data)

    def record(self):
        return signing.record(self.root / "unsigned", self.root / "signed", self.root / "dist", "1.2.3", "release-signing")

    def test_the_records_describe_the_signed_packages(self):
        self.packages("signed", self.signed, b"installer, signed")
        manifest = self.record()
        self.assertEqual((manifest["signing"], manifest["source_commit"]), ("release-signing", "abc123"))
        self.assertEqual(manifest["packaged_binary_sha256"], hashlib.sha256(b"program, signed").hexdigest())
        lines = (self.root / "dist/SHA256SUMS-windows-x86_64").read_text().splitlines()
        self.assertEqual([line.split("  ")[1] for line in lines], [*NAMES, "MANIFEST-windows-x86_64.json"])
        for line in lines:
            checksum, name = line.split("  ")
            self.assertEqual(hashlib.sha256((self.root / "dist" / name).read_bytes()).hexdigest(), checksum)

    def test_a_package_that_was_not_signed_is_refused(self):
        self.packages("signed", self.signed, b"installer")
        with self.assertRaisesRegex(ValueError, "not signed"):
            self.record()

    def test_a_program_that_was_not_signed_is_refused(self):
        self.packages("signed", self.signed | {"Chilpa/chilpa-asio-host32.exe": b"program"}, b"installer, signed")
        with self.assertRaisesRegex(ValueError, "chilpa-asio-host32"):
            self.record()

    def test_a_changed_library_is_refused(self):
        self.packages("signed", self.signed | {"Chilpa/Qt6Core.dll": b"other"}, b"installer, signed")
        with self.assertRaisesRegex(ValueError, "Qt6Core"):
            self.record()

    def test_an_added_file_is_refused(self):
        self.packages("signed", self.signed | {"Chilpa/extra.dll": b"extra"}, b"installer, signed")
        with self.assertRaisesRegex(ValueError, "extra"):
            self.record()

    def test_the_signing_configuration_names_the_same_programs_in_both_packages(self):
        space = "{http://signpath.io/artifact-configuration/v1}"
        outer = ElementTree.parse(SCRIPTS.parent / "packaging/windows/signpath.xml").getroot().find(f"{space}zip-file")
        for package in (f"{space}msi-file", f"{space}zip-file"):
            paths = [include.get("path") for include in outer.find(package).iter(f"{space}include")]
            self.assertEqual({path.rsplit("/", 1)[1] for path in paths}, {name.rsplit("/", 1)[1] for name in signing.SIGNED})


if __name__ == "__main__":
    unittest.main()
