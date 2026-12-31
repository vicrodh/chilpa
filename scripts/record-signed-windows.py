#!/usr/bin/env python3
"""Records the Windows packages that came back signed.

Signing changes the MSI, the portable ZIP and Chilpa's programs inside them,
so the manifest and the checksums made before it no longer match. Before
writing new ones, this checks that nothing but the signed files changed.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import zipfile

from release_platform import windows_assets

SIGNED = {"Chilpa/chilpa-qt.exe", "Chilpa/chilpa-asio-host64.exe", "Chilpa/chilpa-asio-host32.exe"}

spec = importlib.util.spec_from_file_location("package_windows", Path(__file__).with_name("package-windows.py"))
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)


def contents(path):
    with zipfile.ZipFile(path) as archive:
        return {entry.filename: hashlib.sha256(archive.read(entry)).hexdigest()
                for entry in archive.infolist() if not entry.is_dir()}


def record(unsigned, signed, output, version, signing, arch="x86_64"):
    msi, portable, manifest_name = windows_assets(version, arch)
    for name in (msi, portable):
        if not (signed / name).is_file():
            raise ValueError(f"The signed packages have no {name}")
        if package.digest(signed / name) == package.digest(unsigned / name):
            raise ValueError(f"{name} came back unchanged: it was not signed")
    before, after = contents(unsigned / portable), contents(signed / portable)
    if before.keys() != after.keys():
        raise ValueError(f"The signed ZIP holds other files: {sorted(before.keys() ^ after.keys())}")
    changed = {name for name in before if before[name] != after[name]}
    if changed != SIGNED:
        raise ValueError(f"Signing changed other files than Chilpa's programs: {sorted(changed ^ SIGNED)}")
    output.mkdir(parents=True, exist_ok=True)
    for name in (msi, portable):
        shutil.copy2(signed / name, output / name)
    manifest = json.loads((unsigned / manifest_name).read_text())
    manifest.update(packaged_binary_sha256=after["Chilpa/chilpa-qt.exe"], signing=signing)
    package.write_records(manifest, output / msi, output / portable, output / manifest_name)
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--unsigned", type=Path, required=True)
    parser.add_argument("--signed", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--signing", required=True, help="The signing policy, for the manifest.")
    args = parser.parse_args()
    print(json.dumps(record(args.unsigned, args.signed, args.output, args.version, args.signing), indent=2))
