#!/usr/bin/env python3
"""Packs a built Flatpak /app tree as one archive and the list of links that
mount it back at /app, for a remote that installs the tree as extra-data.

The package that consumes it unpacks the archive under /app/extra/chilpa and,
for every line of the layout, links /app/<path> to /app/extra/chilpa/<path>.
"""
import argparse
import hashlib
import lzma
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile

PREFIX = "chilpa"
# The package installs its own desktop entry, metainfo and icon; the rest are
# extension mount points and build records.
EXCLUDED = {
    "share/applications", "share/metainfo", "share/icons", "share/app-info", "share/runtime",
    "lib/debug", "manifest.json", ".ref",
}
# /app/lib and /app/share must stay real directories (the builder mounts
# extensions inside them), and /app/bin holds the package's own files.
SPLIT = ("bin", "lib", "share")


class Refused(Exception):
    pass


def excluded(relative):
    if relative in EXCLUDED:
        return True
    parts = relative.split("/")
    if len(parts) == 1 and parts[0].startswith("manifest-") and parts[0].endswith(".json"):
        return True
    return any("/".join(parts[:i]) in EXCLUDED for i in range(1, len(parts)))


def walk(files):
    """Every kept path under files, relative and sorted, parents first."""
    kept = []
    for root, directories, names in os.walk(files):
        directories.sort()
        base = Path(root).relative_to(files)
        for name in sorted(directories + names):
            relative = (base / name).as_posix()
            if not excluded(relative):
                kept.append(relative)
        directories[:] = [name for name in directories
                          if not excluded((base / name).as_posix()) and not (Path(root) / name).is_symlink()]
    return sorted(kept)


def link_target(relative, target):
    """The target to store for a link at relative: inside the tree, relative."""
    parent = PurePosixPath(relative).parent
    if target.startswith("/"):
        if target != "/app" and not target.startswith("/app/"):
            raise Refused(f"{relative} points outside the tree: {target}")
        inside = target[len("/app"):].lstrip("/") or "."
        target = os.path.relpath(inside, parent.as_posix() or ".")
    resolved = os.path.normpath(os.path.join(parent.as_posix(), target))
    if resolved == ".." or resolved.startswith("../") or os.path.isabs(resolved):
        raise Refused(f"{relative} leaves the tree: {target}")
    return target


def is_elf(path):
    with open(path, "rb") as handle:
        return handle.read(4) == b"\x7fELF"


def search_paths(path):
    """(kind, value) of the file's DT_RPATH or DT_RUNPATH, or None."""
    output = subprocess.run(["readelf", "-d", "-W", str(path)], capture_output=True, text=True).stdout
    for line in output.splitlines():
        for kind in ("RPATH", "RUNPATH"):
            if f"({kind})" in line and "[" in line:
                return kind, line[line.index("[") + 1:line.rindex("]")]
    return None


def relocated(relative, value):
    """value with each /app entry rewritten relative to the file's directory."""
    parent = PurePosixPath(relative).parent.as_posix() or "."
    entries = []
    for entry in value.split(":"):
        if entry == "/app" or entry.startswith("/app/"):
            step = os.path.relpath(entry[len("/app"):].lstrip("/") or ".", parent)
            entry = "$ORIGIN" if step == "." else f"$ORIGIN/{step}"
        entries.append(entry)
    return ":".join(entries)


def layout_lines(kept):
    lines = []
    for relative in kept:
        parts = relative.split("/")
        if parts[0] in SPLIT:
            if len(parts) == 2:
                lines.append(relative)
        elif len(parts) == 1:
            lines.append(relative)
    return sorted(lines)


def read_layout(path):
    return [line.strip() for line in Path(path).read_text().splitlines() if line.strip() and not line.startswith("#")]


def pack(files, version, arch, output, epoch, previous=None):
    files = Path(files)
    if not (files / "bin").is_dir():
        raise Refused(f"{files} is not a Flatpak /app tree: bin/ is missing")
    kept = walk(files)
    output = Path(output)
    output.mkdir(parents=True, exist_ok=True)
    archive = output / f"chilpa-app-tree-{version}-{arch}.tar.xz"
    layout = output / f"chilpa-app-tree-{version}-{arch}.layout"
    rewritten = []
    with tempfile.TemporaryDirectory() as scratch:
        with lzma.open(archive, "wb", format=lzma.FORMAT_XZ, check=lzma.CHECK_CRC64, preset=6) as compressed:
            with tarfile.open(fileobj=compressed, mode="w", format=tarfile.GNU_FORMAT) as tar:
                root = tarfile.TarInfo(PREFIX)
                root.type, root.mode, root.mtime = tarfile.DIRTYPE, 0o755, epoch
                tar.addfile(root)
                for relative in kept:
                    source = files / relative
                    info = tarfile.TarInfo(f"{PREFIX}/{relative}")
                    info.mtime = epoch
                    details = source.lstat()
                    if stat.S_ISLNK(details.st_mode):
                        info.type, info.mode = tarfile.SYMTYPE, 0o777
                        info.linkname = link_target(relative, os.readlink(source))
                        tar.addfile(info)
                    elif stat.S_ISDIR(details.st_mode):
                        info.type, info.mode = tarfile.DIRTYPE, 0o755
                        tar.addfile(info)
                    elif stat.S_ISREG(details.st_mode):
                        info.mode = 0o755 if details.st_mode & 0o111 else 0o644
                        content = source
                        found = search_paths(source) if is_elf(source) else None
                        if found and relocated(relative, found[1]) != found[1]:
                            kind, value = found
                            content = Path(scratch) / relative
                            content.parent.mkdir(parents=True, exist_ok=True)
                            shutil.copyfile(source, content)
                            command = ["patchelf", "--set-rpath", relocated(relative, value), str(content)]
                            if kind == "RPATH":
                                command.insert(1, "--force-rpath")
                            subprocess.run(command, check=True)
                            rewritten.append(f"{relative}: {value} -> {relocated(relative, value)}")
                        info.size = content.stat().st_size
                        with open(content, "rb") as handle:
                            tar.addfile(info, handle)
                    else:
                        raise Refused(f"{relative} is not a file, a folder or a link")
    lines = layout_lines(kept)
    layout.write_text(f"# chilpa-app-tree {version} {arch}\n" + "".join(f"{line}\n" for line in lines))
    changed = []
    if previous:
        before = set(read_layout(previous))
        changed = [f"-{line}" for line in sorted(before - set(lines))] + [f"+{line}" for line in sorted(set(lines) - before)]
    return archive, layout, rewritten, changed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--files", required=True, help="The built tree that is /app.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--arch", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--previous-layout", help="The layout of the last published release, to report a change.")
    parser.add_argument("--epoch", type=int, help="Timestamp for every entry; defaults to SOURCE_DATE_EPOCH, else the commit's time.")
    args = parser.parse_args()
    epoch = args.epoch
    if epoch is None and os.environ.get("SOURCE_DATE_EPOCH"):
        epoch = int(os.environ["SOURCE_DATE_EPOCH"])
    if epoch is None:
        here = Path(__file__).resolve().parent
        epoch = int(subprocess.check_output(["git", "-C", str(here), "log", "-1", "--format=%ct"], text=True).strip())
    try:
        archive, layout, rewritten, changed = pack(args.files, args.version, args.arch, args.output, epoch, args.previous_layout)
    except Refused as error:
        sys.exit(f"flatpak-app-tree: {error}")
    for line in rewritten:
        print(f"search path: {line}")
    if changed:
        print(f"::warning::The /app layout changed since the last release; the remote's copy of the layout needs a refresh: {' '.join(changed)}")
    with archive.open("rb") as handle:
        digest = hashlib.file_digest(handle, "sha256").hexdigest()
    print(f"{archive.name} {archive.stat().st_size} {digest}")
    print(f"{layout.name} {len(read_layout(layout))} links")


if __name__ == "__main__":
    main()
