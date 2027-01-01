#!/usr/bin/env python3
"""I package one Linux binary as a tarball, DEB, RPM and updateable AppImage."""
import argparse
import hashlib
import gzip
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
from release_version import release_notes, release_version, update_information
from release_platform import architecture
from package_native import package_native
from appimage_audio_runtime import pipewire_runtime, check_appdir_audio, defer_host_audio


def check_glibc(path, maximum):
    if path.is_symlink() or not path.is_file():
        return
    with path.open("rb") as stream:
        if stream.read(4) != b"\x7fELF":
            return
    symbols = subprocess.check_output(["readelf", "--version-info", str(path)], text=True)
    versions = [tuple(map(int, match.split("."))) for match in re.findall(r"GLIBC_(\d+\.\d+)", symbols)]
    if versions and max(versions) > tuple(map(int, maximum.split("."))):
        required = ".".join(map(str, max(versions)))
        raise SystemExit(f"{path.name} requires glibc {required}; the release limit is {maximum}.")


root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--binary", type=Path, required=True)
parser.add_argument("--film", type=Path, help="The program that plays video covers, put beside the application.")
parser.add_argument("--version", required=True)
parser.add_argument("--repository", required=True)
parser.add_argument("--tools", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
parser.add_argument("--arch", choices=("x86_64", "aarch64"), default=architecture())
parser.add_argument("--glibc-max", help="Fail when the binary requires a newer glibc, such as 2.39.")
args = parser.parse_args()
try:
    identity = release_version(args.version)
except ValueError as error:
    parser.error(str(error))
if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", args.repository):
    parser.error("I require a repository in owner/name form.")
args.binary = args.binary.resolve(strict=True)
args.tools = args.tools.resolve(strict=True)
args.output = args.output.resolve()
args.output.mkdir(parents=True, exist_ok=True)
header = subprocess.check_output(["readelf", "-h", str(args.binary)], text=True)
machine = "Advanced Micro Devices X86-64" if args.arch == "x86_64" else "AArch64"
if machine not in header:
    parser.error("The executable architecture differs from the requested package.")
if args.film:
    args.film = args.film.resolve(strict=True)
if args.glibc_max:
    check_glibc(args.binary, args.glibc_max)
    if args.film:
        check_glibc(args.film, args.glibc_max)
locked = json.loads((root / "packaging/linux/tools.lock.json").read_text())[args.arch]
for tool in locked.values():
    path = args.tools / tool["asset"]
    if hashlib.file_digest(path.open("rb"), "sha256").hexdigest() != tool["sha256"]:
        raise SystemExit(f"Unverified packaging tool: {path.name}")
    if "executable" in tool:
        with tarfile.open(path) as archive:
            with archive.extractfile(tool["executable"]) as source:
                expected = hashlib.file_digest(source, "sha256").hexdigest()
        executable = args.tools / tool["executable"]
        if hashlib.file_digest(executable.open("rb"), "sha256").hexdigest() != expected:
            raise SystemExit(f"Unverified extracted executable: {executable.name}")

epoch = int(os.environ.get("SOURCE_DATE_EPOCH", subprocess.check_output(["git", "show", "-s", "--format=%ct", "HEAD"], cwd=root, text=True).strip()))
commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
manifest = {"version": args.version, "prerelease": identity["prerelease"], "source_commit": commit, "platform": f"linux-{args.arch}", "source_date_epoch": epoch,
            "plugin_protocol": json.loads((root / "vendor/chilpa-plugin-api/ORIGIN.json").read_text()),
            "binary_sha256": hashlib.file_digest(args.binary.open("rb"), "sha256").hexdigest()}
with tempfile.TemporaryDirectory(prefix="chilpa-package-", dir=args.output.parent) as directory:
    work = Path(directory)
    plain = work / f"chilpa-{args.version}"
    plain.mkdir()
    shutil.copy2(args.binary, plain / "chilpa-qt")
    if args.film:
        shutil.copy2(args.film, plain / "chilpa-cover-film")
    shutil.copy2(root / "LICENSE", plain / "LICENSE")
    shutil.copy2(root / "packaging/linux/app.chilpa.Chilpa.desktop", plain / "app.chilpa.Chilpa.desktop")
    plain_icons = plain / "icons/hicolor/512x512/apps"
    plain_icons.mkdir(parents=True)
    shutil.copy2(root / "assets/logo.png", plain_icons / "app.chilpa.Chilpa.png")
    notices = plain / "licenses"
    shutil.copytree(root / "licenses", notices)
    shutil.copy2(root / "vendor/chilpa-plugin-api/LICENSE", notices / "plugin-protocol-MIT.txt")
    shutil.copy2(root / "packaging/linux/Inter-OFL.txt", notices / "Inter-OFL.txt")
    (plain / "MANIFEST.json").write_text(json.dumps(manifest, indent=2) + "\n")
    # The record that lets an extracted tarball update itself; packages and AppImages carry other records.
    (plain / "release.json").write_text(json.dumps({"repository":args.repository,"version":args.version,"kind":"tarball"}) + "\n")
    runtime = args.binary.parent / "compat-runtime"
    if runtime.is_dir():
        shutil.copytree(runtime, plain / "compat-runtime")
    archive = args.output / f"chilpa-{args.version}-linux-{args.arch}.tar.gz"
    def normalize(info):
        info.uid = info.gid = 0
        info.uname = info.gname = "root"
        info.mtime = epoch
        return info
    with archive.open("wb") as destination:
        with gzip.GzipFile(filename="", fileobj=destination, mode="wb", mtime=epoch) as compressed:
            with tarfile.open(fileobj=compressed, mode="w") as output:
                output.add(plain, arcname=plain.name, filter=normalize)
    appdir = work / "AppDir"
    bin_dir = appdir / "usr/bin"
    bin_dir.mkdir(parents=True)
    shutil.copy2(args.binary, bin_dir / "chilpa-qt")
    if runtime.is_dir():
        shutil.copytree(runtime, bin_dir / "compat-runtime")
    desktop = work / "app.chilpa.Chilpa.desktop"
    desktop.write_text((root / "packaging/linux/app.chilpa.Chilpa.desktop").read_text().replace("Exec=/usr/bin/chilpa-qt", "Exec=chilpa-qt"))
    icon = work / "app.chilpa.Chilpa.png"
    shutil.copy2(root / "assets/logo.png", icon)
    subprocess.run(["desktop-file-validate", str(desktop)], check=True)
    qml = work / "qml-sources"
    qml.mkdir()
    for path in sorted((root / "crates").glob("chilpa-qt*/qml")):
        shutil.copytree(path, qml / path.parent.name)
    qmake = os.environ.get("QMAKE") or shutil.which("qmake6") or shutil.which("qmake")
    if not qmake:
        raise SystemExit("Qt's qmake is required to package the runtime.")
    plugins = Path(subprocess.check_output([qmake, "-query", "QT_INSTALL_PLUGINS"], text=True).strip())
    platforms = [name for name in ("libqoffscreen.so", "libqwayland.so", "libqwayland-generic.so", "libqwayland-egl.so")
                 if (plugins / "platforms" / name).is_file()]
    environment = dict(os.environ, APPIMAGE_EXTRACT_AND_RUN="1", NO_STRIP="1", QMAKE=qmake, QML_SOURCES_PATHS=str(qml), ARCH=args.arch,
                       EXTRA_PLATFORM_PLUGINS=";".join(platforms))
    environment["PATH"] = str(args.tools) + os.pathsep + environment["PATH"]
    subprocess.run([str(args.tools / locked["linuxdeploy"]["asset"]), "--appimage-extract-and-run", "--appdir", str(appdir),
                    "-e", str(bin_dir / "chilpa-qt"), "--library", str(pipewire_runtime(args.binary)),
                    "-d", str(desktop), "-i", str(icon), "--plugin", "qt"],
                   cwd=work, env=environment, check=True)
    # I deploy Wayland's runtime plugins too: the platform plugin alone cannot
    # create a window or deliver its icon through the compositor's shell.
    wayland = []
    for name in ("wayland-shell-integration", "wayland-graphics-integration-client", "wayland-decoration-client"):
        origin = plugins / name
        if origin.is_dir():
            destination = appdir / "usr/plugins" / name
            shutil.copytree(origin, destination, dirs_exist_ok=True)
            wayland.extend(["--deploy-deps-only", str(destination)])
    if not list((appdir / "usr/plugins/wayland-shell-integration").glob("*xdg-shell*.so")):
        raise SystemExit("The Wayland XDG shell integration is missing.")
    subprocess.run([str(args.tools / locked["linuxdeploy"]["asset"]), "--appimage-extract-and-run", "--appdir", str(appdir),
                    *wayland], cwd=work, env=environment, check=True)
    # Only now, so that no copy of libva comes with it: the graphics driver it
    # loads is the system's and wants the system's own.
    if args.film:
        shutil.copy2(args.film, bin_dir / "chilpa-cover-film")
    updater = bin_dir / "chilpa-appimage-updater.AppImage"
    shutil.copy2(args.tools / locked["updater"]["asset"], updater)
    shutil.copy2(root / "packaging/linux/chilpa-restart", bin_dir / "chilpa-restart")
    release_data = appdir / "usr/share/chilpa"
    release_data.mkdir(parents=True)
    (release_data / "release.json").write_text(json.dumps({"repository":args.repository,"version":args.version}) + "\n")
    licenses = appdir / "usr/share/licenses/chilpa"
    shutil.copytree(root / "licenses", licenses)
    shutil.copy2(root / "LICENSE", licenses / "LICENSE")
    shutil.copy2(root / "vendor/chilpa-plugin-api/LICENSE", licenses / "plugin-protocol-MIT.txt")
    for name in ("Inter-OFL.txt", "Qt-LGPL-3.0.txt", "Qt-GPL-3.0.txt"):
        shutil.copy2(root / "packaging/linux" / name, licenses / name)
    (licenses / "Qt-source.txt").write_text("Qt runtime source and notices: https://code.qt.io/\nQt version: " + subprocess.check_output([qmake, "-query", "QT_VERSION"], text=True))
    (licenses / "AppImageUpdate.txt").write_text("I bundle AppImageUpdate unmodified under its MIT license.\nSource: https://github.com/AppImage/AppImageUpdate\n" + (root / "packaging/linux/AppImageUpdate-LICENSE.txt").read_text())
    qt_root = Path(subprocess.check_output([qmake, "-query", "QT_INSTALL_PREFIX"], text=True).strip())
    qt_licenses = qt_root / "Licenses"
    if qt_licenses.is_dir():
        shutil.copytree(qt_licenses, licenses / "Qt")
    for required in ("libqoffscreen.so",):
        if not list(appdir.rglob(required)):
            raise SystemExit(f"Missing Qt platform plugin: {required}")
    if not list(appdir.rglob("libqwayland*.so")):
        raise SystemExit("The Wayland platform plugin is missing.")
    if not (bin_dir / "qt.conf").exists() or not list(appdir.rglob("libeffectsplugin.so")):
        raise SystemExit("The deployed Qt Quick runtime is incomplete.")
    # linuxdeploy can leave or relink the executable it deployed. The native
    # packages and AppImage must carry the exact binary the caller supplied.
    shutil.copy2(args.binary, bin_dir / "chilpa-qt")
    (bin_dir / "chilpa-qt").chmod(0o755)
    if args.glibc_max:
        for deployed in sorted(appdir.rglob("*")):
            check_glibc(deployed, args.glibc_max)
    native = package_native(appdir, root, args.tools / "nfpm", args.output, args.version, args.arch, args.glibc_max or "2.39")
    # AppImage catalogs read the AppStream metainfo from inside the image; the
    # AppImage lint looks for it under the legacy *.appdata.xml name.
    metainfo = appdir / "usr/share/metainfo/app.chilpa.Chilpa.appdata.xml"
    metainfo.parent.mkdir(parents=True)
    shutil.copy2(root / "packaging/linux/app.chilpa.Chilpa.metainfo.xml", metainfo)
    subprocess.run(["appstreamcli", "validate-tree", "--no-net", str(appdir)], check=True)
    # The image keeps its audio client libraries apart, for a system without
    # any; native packages were made from the tree before this and use the
    # system's (`appimage_audio_runtime.py`).
    defer_host_audio(appdir, args.arch)
    check_appdir_audio(appdir)
    information = update_information(args.repository, args.version, args.arch)
    image = args.output / f"Chilpa-{args.version}-{args.arch}.AppImage"
    subprocess.run([str(args.tools / locked["appimagetool"]["asset"]), "--appimage-extract-and-run", "--no-appstream",
                    "--runtime-file", str(args.tools / locked["runtime"]["asset"]),
                    "--mksquashfs-opt", "-processors", "--mksquashfs-opt", "2",
                    "--updateinformation", information, str(appdir), str(image)], cwd=args.output, env=environment, check=True)
    if not Path(str(image) + ".zsync").is_file():
        raise SystemExit("No delta update metadata was generated.")
    image.chmod(0o755)
    runtime_environment = dict(os.environ)
    runtime_environment.pop("APPIMAGE_EXTRACT_AND_RUN", None)
    embedded = subprocess.check_output([str(image), "--appimage-updateinformation"], env=runtime_environment, text=True).strip()
    if embedded != information:
        raise SystemExit("The AppImage update information does not match its release channel.")
    manifest_path = args.output / f"MANIFEST-linux-{args.arch}.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
notes = args.output / "RELEASE-NOTES.md"
notes.write_text(release_notes(root, args.version))
assets = [archive, *native, image, Path(str(image) + ".zsync"), manifest_path, notes]
(args.output / f"SHA256SUMS-linux-{args.arch}").write_text("".join(f"{hashlib.file_digest(path.open('rb'), 'sha256').hexdigest()}  {path.name}\n" for path in assets))
print("Packaged " + ", ".join(path.name for path in assets))
