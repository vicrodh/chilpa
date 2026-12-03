"""The /app tree archive keeps every path inside the tree, leaves out what the
consuming package installs itself, and is the same bytes on every run."""
import hashlib
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("flatpak_app_tree", SCRIPTS / "flatpak-app-tree.py")
app_tree = importlib.util.module_from_spec(spec)
spec.loader.exec_module(app_tree)
pack, Refused, read_layout = app_tree.pack, app_tree.Refused, app_tree.read_layout

EPOCH = 1764633600


def write(path, text="x", executable=False):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    if executable:
        path.chmod(0o755)


def tree(root):
    files = root / "files"
    write(files / "bin/chilpa-qt", "binary", executable=True)
    write(files / "lib/libpipewire-0.3.so.0", "library")
    write(files / "lib/perl5/strict.pm", "1;")
    (files / "lib/debug").mkdir(parents=True)
    write(files / "libexec/chilpa-plugin-runner", "runner", executable=True)
    write(files / "share/applications/app.chilpa.Chilpa.desktop", "[Desktop Entry]")
    write(files / "share/licenses/chilpa/LICENSE", "MIT")
    write(files / "manifest.json", "{}")
    write(files / "manifest-base-1.json", "{}")
    return files


def members(archive):
    with tarfile.open(archive) as tar:
        return {member.name: member for member in tar.getmembers()}


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


class AppTreeTest(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.root = Path(self.scratch.name)
        self.files = tree(self.root)

    def tearDown(self):
        self.scratch.cleanup()

    def test_layout_links_children_of_bin_lib_and_share_and_whole_other_entries(self):
        archive, layout, _, _ = pack(self.files, "0.1.4", "x86_64", self.root / "out", EPOCH)
        self.assertEqual(archive.name, "chilpa-app-tree-0.1.4-x86_64.tar.xz")
        self.assertEqual(layout.read_text().splitlines()[0], "# chilpa-app-tree 0.1.4 x86_64")
        self.assertEqual(read_layout(layout), ["bin/chilpa-qt", "lib/libpipewire-0.3.so.0", "lib/perl5", "libexec", "share/licenses"])

    def test_the_package_files_and_mount_points_stay_out_of_the_archive(self):
        archive, _, _, _ = pack(self.files, "0.1.4", "x86_64", self.root / "out", EPOCH)
        names = members(archive)
        self.assertIn("chilpa/bin/chilpa-qt", names)
        self.assertIn("chilpa/lib/perl5/strict.pm", names)
        for left_out in ("chilpa/share/applications", "chilpa/lib/debug", "chilpa/manifest.json", "chilpa/manifest-base-1.json"):
            self.assertNotIn(left_out, names)
        self.assertEqual(names["chilpa/bin/chilpa-qt"].mode, 0o755)
        self.assertEqual(names["chilpa/lib/perl5/strict.pm"].mode, 0o644)
        self.assertTrue(all(member.uid == 0 and member.gid == 0 and member.mtime == EPOCH for member in names.values()))

    def test_an_absolute_link_into_app_is_stored_relative(self):
        (self.files / "bin/perl").symlink_to("/app/lib/perl5/strict.pm")
        archive, _, _, _ = pack(self.files, "0.1.4", "x86_64", self.root / "out", EPOCH)
        self.assertEqual(members(archive)["chilpa/bin/perl"].linkname, "../lib/perl5/strict.pm")

    def test_a_link_out_of_the_tree_is_refused(self):
        for target in ("/etc/passwd", "../../outside"):
            with self.subTest(target=target):
                link = self.files / "lib/escape"
                if link.is_symlink():
                    link.unlink()
                link.symlink_to(target)
                with self.assertRaises(Refused):
                    pack(self.files, "0.1.4", "x86_64", self.root / "out", EPOCH)

    def test_two_runs_give_the_same_bytes(self):
        first, first_layout, _, _ = pack(self.files, "0.1.4", "x86_64", self.root / "one", EPOCH)
        os.utime(self.files / "bin/chilpa-qt", (0, 0))
        second, second_layout, _, _ = pack(self.files, "0.1.4", "x86_64", self.root / "two", EPOCH)
        self.assertEqual(digest(first), digest(second))
        self.assertEqual(first_layout.read_text(), second_layout.read_text())

    def test_a_changed_layout_is_reported(self):
        _, layout, _, _ = pack(self.files, "0.1.3", "x86_64", self.root / "old", EPOCH)
        write(self.files / "share/pipewire/client.conf", "conf")
        _, _, _, changed = pack(self.files, "0.1.4", "x86_64", self.root / "new", EPOCH, previous=layout)
        self.assertEqual(changed, ["+share/pipewire"])

    @unittest.skipUnless(shutil.which("patchelf") and shutil.which("readelf") and shutil.which("cc"), "needs cc, patchelf and readelf")
    def test_a_search_path_into_app_becomes_origin_relative(self):
        source = self.root / "empty.c"
        source.write_text("int value;\n")
        library = self.files / "lib/pipewire-0.3/libpipewire-module-rt.so"
        library.parent.mkdir(parents=True)
        subprocess.run(["cc", "-shared", "-o", str(library), str(source), "-Wl,--disable-new-dtags,-rpath,/app/lib/pipewire-0.3:/usr/lib"], check=True)
        archive, _, rewritten, _ = pack(self.files, "0.1.4", "x86_64", self.root / "out", EPOCH)
        self.assertEqual(rewritten, ["lib/pipewire-0.3/libpipewire-module-rt.so: /app/lib/pipewire-0.3:/usr/lib -> $ORIGIN:/usr/lib"])
        unpacked = self.root / "unpacked"
        with tarfile.open(archive) as tar:
            tar.extractall(unpacked, filter="data")
        self.assertEqual(app_tree.search_paths(unpacked / "chilpa/lib/pipewire-0.3/libpipewire-module-rt.so"), ("RPATH", "$ORIGIN:/usr/lib"))
        self.assertEqual(app_tree.search_paths(library), ("RPATH", "/app/lib/pipewire-0.3:/usr/lib"))


if __name__ == "__main__":
    unittest.main()
