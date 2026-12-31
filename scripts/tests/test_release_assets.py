"""I reject incomplete releases, mixed commits and unverified downloads."""
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
from release_platform import WINDOWS_ARCHITECTURES, architecture, linux_assets, macos_assets, windows_assets
from release_version import update_information

spec = importlib.util.spec_from_file_location("assemble_release", SCRIPTS / "assemble-release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class ReleaseAssetsTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.source = Path(self.directory.name) / "downloaded"
        self.output = Path(self.directory.name) / "dist"
        for system, names, architectures in (("linux", linux_assets, ("x86_64", "aarch64")),
                                             ("macos", macos_assets, ("x86_64", "aarch64")),
                                             ("windows", windows_assets, WINDOWS_ARCHITECTURES)):
            for arch in architectures:
                folder = self.source / f"chilpa-{system}-{arch}"
                folder.mkdir(parents=True)
                sums = []
                for name in names("1.2.3", arch):
                    path = folder / name
                    if name.startswith("MANIFEST"):
                        path.write_text(json.dumps(dict(version="1.2.3", source_commit="abc123", platform=f"{system}-{arch}")))
                    else:
                        path.write_bytes(b"release payload")
                    sums.append(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {name}\n")
                (folder / f"SHA256SUMS-{system}-{arch}").write_text("".join(sums))

    def assemble(self, commit="abc123"):
        notes = Path(self.directory.name) / "notes" / "docs" / "v1.2.3"
        notes.mkdir(parents=True, exist_ok=True)
        (notes / "TAG_DETAILS.md").write_text("# 1.2.3 - Details\n\nWelcome.\n")
        (notes / "CHANGELOG.md").write_text("# Chilpa 1.2.3\n\n- A change.\n")
        release.assemble(self.source, self.output, "1.2.3", commit, Path(self.directory.name) / "notes")

    def test_complete_release_has_all_formats_and_one_checksum_file(self):
        self.assemble()
        self.assertEqual(len(list(self.output.iterdir())), 24)
        for record in (self.output / "SHA256SUMS").read_text().splitlines():
            digest, name = record.split("  ")
            self.assertEqual(hashlib.sha256((self.output / name).read_bytes()).hexdigest(), digest)

    def test_release_notes_are_the_tag_details_every_download_and_a_link_to_the_changelog(self):
        self.assemble()
        notes = (self.output / "RELEASE-NOTES.md").read_text()
        self.assertTrue(notes.startswith("# 1.2.3 - Details\n\nWelcome.\n\n## Downloads\n"), notes[:80])
        self.assertTrue(notes.endswith("\n\n[Full changelog](https://github.com/vicrodh/chilpa/blob/v1.2.3/docs/v1.2.3/CHANGELOG.md)\n"))
        self.assertNotIn("A change.", notes, "the changelog stays behind its link")
        unlisted = ("MANIFEST-", "install.sh", "RELEASE-NOTES.md")
        for path in self.output.iterdir():
            if not path.name.startswith(unlisted) and not path.name.endswith(".zsync"):
                self.assertIn(f"/releases/download/v1.2.3/{path.name})", notes, "every download is linked")
        self.assertIn("/releases/download/v1.2.3/Chilpa-1.2.3-x86_64.flatpak)", notes)
        rows = [line for line in notes.splitlines() if line.startswith("|")]
        self.assertEqual(rows[0], "| System | x86_64 | ARM64 |")
        self.assertTrue(all(row.count(" |") == 3 for row in rows), "three columns in every row")

    def test_release_notes_say_whether_the_windows_packages_are_signed(self):
        folder = self.source / "chilpa-windows-x86_64"
        manifest, sums = folder / "MANIFEST-windows-x86_64.json", folder / "SHA256SUMS-windows-x86_64"
        for policy, said in (("none", "not code-signed yet"), ("test-signing", "not code-signed yet"),
                             ("release-signing", "signed by SignPath Foundation")):
            before = hashlib.sha256(manifest.read_bytes()).hexdigest()
            manifest.write_text(json.dumps(json.loads(manifest.read_text()) | {"signing": policy}))
            sums.write_text(sums.read_text().replace(before, hashlib.sha256(manifest.read_bytes()).hexdigest()))
            self.assemble()
            self.assertIn(said, (self.output / "RELEASE-NOTES.md").read_text(), policy)

    def test_release_notes_need_the_changelog_they_link_to(self):
        notes = Path(self.directory.name) / "notes" / "docs" / "v1.2.3"
        notes.mkdir(parents=True)
        (notes / "TAG_DETAILS.md").write_text("# 1.2.3\n")
        with self.assertRaisesRegex(FileNotFoundError, "changelog"):
            release.assemble(self.source, self.output, "1.2.3", "abc123", Path(self.directory.name) / "notes")

    def test_missing_rpm_blocks_the_entire_release(self):
        (self.source / "chilpa-linux-aarch64/chilpa-1.2.3-1.aarch64.rpm").unlink()
        with self.assertRaisesRegex(ValueError, "Missing or unverified"):
            self.assemble()
        self.assertFalse(self.output.exists())

    def test_corrupt_payload_blocks_the_entire_release(self):
        (self.source / "chilpa-macos-x86_64/Chilpa-1.2.3-macos-x86_64.dmg").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "Missing or unverified"):
            self.assemble()
        self.assertFalse(self.output.exists())

    def test_missing_windows_installer_blocks_the_entire_release(self):
        (self.source / "chilpa-windows-x86_64/Chilpa-1.2.3-windows-x86_64.msi").unlink()
        with self.assertRaisesRegex(ValueError, "Missing or unverified"):
            self.assemble()
        self.assertFalse(self.output.exists())

    def test_mixed_source_commits_cannot_be_published(self):
        with self.assertRaisesRegex(ValueError, "Mismatched release identity"):
            self.assemble("other")
        self.assertFalse(self.output.exists())

    def test_architecture_aliases_and_delta_channels(self):
        self.assertEqual(architecture("arm64"), "aarch64")
        self.assertEqual(architecture("amd64"), "x86_64")
        for arch in ("x86_64", "aarch64"):
            self.assertTrue(update_information("example/player", "1.2.3", arch).endswith(f"-{arch}.AppImage.zsync"))
            self.assertIn("|v1.2.3-beta|", update_information("example/player", "1.2.3-beta", arch))
        with self.assertRaises(ValueError):
            architecture("armv7")
