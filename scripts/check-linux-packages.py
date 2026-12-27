#!/usr/bin/env python3
"""I extract and start the actual native package payloads in private profiles."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
from appimage_audio_runtime import check_appimage_audio, check_native_audio


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--dist", type=Path, required=True)
parser.add_argument("--version", required=True)
parser.add_argument("--arch", choices=("x86_64", "aarch64"), required=True)
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
deb_arch = "amd64" if args.arch == "x86_64" else "arm64"
deb = args.dist.resolve() / f"chilpa_{args.version}_{deb_arch}.deb"
rpm = args.dist.resolve() / f"chilpa-{args.version}-1.{args.arch}.rpm"
tarball = args.dist.resolve() / f"chilpa-{args.version}-linux-{args.arch}.tar.gz"
manifest = json.loads((args.dist / f"MANIFEST-linux-{args.arch}.json").read_text())
with tarfile.open(tarball) as archive:
    prefix = f"chilpa-{args.version}"
    for member in archive.getmembers():
        assert member.name == prefix or member.name.startswith(prefix + "/")
        assert ".." not in Path(member.name).parts
    for name in ("LICENSE", "app.chilpa.Chilpa.desktop", "icons/hicolor/512x512/apps/app.chilpa.Chilpa.png"):
        assert archive.getmember(f"{prefix}/{name}").isfile()
    with archive.extractfile(f"{prefix}/release.json") as stream:
        record = json.load(stream)
    assert record["kind"] == "tarball" and record["version"] == args.version
    executable = archive.getmember(f"{prefix}/chilpa-qt")
    assert executable.isfile() and executable.mode & 0o111
    with archive.extractfile(executable) as stream:
        assert hashlib.file_digest(stream, "sha256").hexdigest() == manifest["binary_sha256"]
    film = archive.getmember(f"{prefix}/chilpa-cover-film")
    assert film.isfile() and film.mode & 0o111
check_appimage_audio(args.dist.resolve() / f"Chilpa-{args.version}-{args.arch}.AppImage")
assert subprocess.check_output(["dpkg-deb", "--field", str(deb), "Architecture"], text=True).strip() == deb_arch
assert subprocess.check_output(["rpm", "-qp", "--queryformat", "%{ARCH}", str(rpm)], text=True).strip() == args.arch
depends = subprocess.check_output(["dpkg-deb", "--field", str(deb), "Depends"], text=True)
assert "libpipewire-0.3-0" in depends and "libpulse0" in depends, depends
requires = subprocess.check_output(["rpm", "-qp", "--requires", str(rpm)], text=True)
assert "libpipewire-0.3.so.0()(64bit)" in requires and "libpulse.so.0()(64bit)" in requires, requires
for kind, package in (("deb", deb), ("rpm", rpm)):
    with tempfile.TemporaryDirectory(prefix=f"chilpa-{kind}-smoke-") as directory:
        payload = Path(directory)
        if kind == "deb":
            subprocess.run(["dpkg-deb", "--extract", str(package), str(payload)], check=True)
        else:
            with tempfile.TemporaryFile() as archive:
                subprocess.run(["rpm2cpio", str(package)], stdout=archive, check=True)
                archive.seek(0)
                subprocess.run(["cpio", "--extract", "--make-directories", "--no-absolute-filenames"], cwd=payload, stdin=archive, check=True)
        check_native_audio(payload)
        binary = payload / "opt/chilpa/bin/chilpa-qt"
        assert os.readlink(payload / "usr/bin/chilpa-qt") == "/opt/chilpa/bin/chilpa-qt"
        assert (binary.parent / "qt.conf").is_file()
        assert os.access(binary.parent / "chilpa-cover-film", os.X_OK)
        # The graphics driver wants the system's libva, never one of ours.
        assert not list(payload.rglob("libva*.so*"))
        assert not (binary.parent / "chilpa-appimage-updater.AppImage").exists()
        assert not (payload / "opt/chilpa/share/chilpa/release.json").exists()
        assert (payload / "usr/share/applications/app.chilpa.Chilpa.desktop").is_file()
        assert (payload / "usr/share/icons/hicolor/512x512/apps/app.chilpa.Chilpa.png").is_file()
        environment = dict(os.environ)
        for key in ("LD_LIBRARY_PATH", "QT_PLUGIN_PATH", "QML_IMPORT_PATH", "QML2_IMPORT_PATH"):
            environment.pop(key, None)
        subprocess.run([str(root / "scripts/check-qml-startup.sh"), str(binary)], env=environment, check=True)
