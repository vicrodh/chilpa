#!/usr/bin/env python3
"""I package a deployed Windows build as an MSI and a portable ZIP.

The input is the folder scripts/qt-run.sh leaves on Windows: chilpa-qt.exe,
the Qt windeployqt copied beside it and the ASIO hosts. Only those go into
the packages, with Chilpa's licenses; the build's own records stay out.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

from release_platform import architecture, windows_assets

# What qt-run.sh writes beside the build for itself, not for the user.
BUILD_RECORDS = {"MANIFEST.txt", "SHA256SUMS", "windeployqt.log"}
REQUIRED = ("chilpa-qt.exe", "chilpa-asio-host64.exe", "chilpa-asio-host32.exe", "Qt6Core.dll", "platforms/qwindows.dll")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def stage(deployed, staging, root, qt_version):
    for name in REQUIRED:
        if not (deployed / name).is_file():
            raise SystemExit(f"The deployed folder has no {name}: run scripts/qt-run.sh with NORUN=1 first.")
    # The installer asks for the x64 Visual C++ runtime alone.
    if b"vcruntime140" in (deployed / "chilpa-asio-host32.exe").read_bytes().lower():
        raise SystemExit("chilpa-asio-host32.exe needs the x86 Visual C++ runtime: it is built with +crt-static.")
    for entry in deployed.iterdir():
        if entry.name in BUILD_RECORDS:
            continue
        target = staging / entry.name
        if entry.is_dir():
            shutil.copytree(entry, target)
        else:
            shutil.copy2(entry, target)
    licenses = staging / "licenses"
    shutil.copytree(root / "licenses", licenses)
    shutil.copy2(root / "LICENSE", licenses / "LICENSE")
    shutil.copy2(root / "vendor/chilpa-plugin-api/LICENSE", licenses / "plugin-protocol-MIT.txt")
    for name in ("Inter-OFL.txt", "Qt-LGPL-3.0.txt", "Qt-GPL-3.0.txt"):
        shutil.copy2(root / "packaging/linux" / name, licenses / name)
    (licenses / "Qt-source.txt").write_text(f"Qt runtime source and notices: https://code.qt.io/\nQt version: {qt_version}\n", newline="\n")


def build_msi(staging, root, version, output):
    wix = shutil.which("wix")
    if not wix:
        raise SystemExit("WiX 5 is not on PATH: dotnet tool install --global wix --version 5.0.2")
    subprocess.run([wix, "build", str(root / "packaging/windows/chilpa.wxs"), "-arch", "x64",
                    "-d", f"SourceDir={staging}", "-d", f"ProductVersion={msi_version(version)}",
                    "-d", f"IconPath={root / 'packaging/windows/chilpa.ico'}", "-o", str(output)], check=True)
    for leftover in output.parent.glob(output.stem + ".wixpdb"):
        leftover.unlink()


def msi_version(version):
    """An MSI version is up to three numbers; a pre-release suffix is not one."""
    numbers = version.split("-", 1)[0].split("+", 1)[0].split(".")
    if len(numbers) != 3 or not all(part.isdigit() for part in numbers):
        raise SystemExit(f"{version} is not a release version x.y.z")
    return ".".join(numbers)


def build_zip(staging, output):
    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(staging.rglob("*")):
            if path.is_file():
                archive.write(path, Path("Chilpa") / path.relative_to(staging))


def write_records(manifest, msi, portable, manifest_path):
    # LF on Windows too: sha256sum --check reads a CR as part of the name.
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", newline="\n")
    manifest_path.with_name(manifest_path.name.replace("MANIFEST-", "SHA256SUMS-").removesuffix(".json")).write_text(
        "".join(f"{digest(path)}  {path.name}\n" for path in (msi, portable, manifest_path)), newline="\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deployed", type=Path, required=True, help="The folder qt-run.sh deployed.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--arch", default="x86_64")
    args = parser.parse_args()
    arch = architecture(args.arch)
    if arch != "x86_64":
        raise SystemExit("Chilpa is packaged for 64-bit x86 Windows only.")
    root = Path(__file__).resolve().parents[1]
    args.output.mkdir(parents=True, exist_ok=True)
    qmake = shutil.which("qmake") or shutil.which("qmake6")
    qt_version = subprocess.check_output([qmake, "-query", "QT_VERSION"], text=True).strip() if qmake else "unknown"
    names = windows_assets(args.version, arch)
    msi, portable, manifest_path = (args.output / name for name in names)
    with tempfile.TemporaryDirectory(prefix="chilpa-windows-") as directory:
        staging = Path(directory) / "Chilpa"
        staging.mkdir()
        stage(args.deployed, staging, root, qt_version)
        build_msi(staging, root, args.version, msi)
        build_zip(staging, portable)
        binary = digest(staging / "chilpa-qt.exe")
        files = sum(1 for path in staging.rglob("*") if path.is_file())
    record = (args.deployed / "MANIFEST.txt")
    built = dict(line.split("=", 1) for line in record.read_text().splitlines() if "=" in line) if record.is_file() else {}
    commit = built.get("source_commit") or subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    if built.get("source_state", "clean") != "clean":
        raise SystemExit("The deployed build is not from a clean tree; a release is packaged only from one.")
    manifest = dict(version=args.version, source_commit=commit, platform=f"windows-{arch}", qt_version=qt_version,
                    packaged_binary_sha256=binary, files=files, installer="msi-per-user", signing="none",
                    requires="Microsoft Visual C++ Redistributable x64 (checked by the installer)")
    write_records(manifest, msi, portable, manifest_path)
    print(json.dumps(manifest, indent=2))
    print(f"I packaged {msi.name} and {portable.name}.")


if __name__ == "__main__":
    sys.exit(main())
