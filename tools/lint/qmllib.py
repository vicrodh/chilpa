"""What the QML checks share: where the tree is, its layers, and a scanner
that tells code from comments and strings.

The layers, lowest first. A file belongs to the directory it sits in right
under `qml/`; a file at the top of `qml/` is the window itself.
"""
import re
import subprocess
from pathlib import Path

ROOT = Path(
    subprocess.run(
        ["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True
    ).stdout.strip()
)
QML = ROOT / "crates/chilpa-qt/qml"
# The kit is the tree every other one stands on: the theme and the
# primitives. Its layers sit below the same layers of any other tree.
KIT = ROOT / "crates/chilpa-qt-kit/qml"
# The shell is several QML trees with the same layers: the kit, the window's,
# and one per feature crate. They import each other's lower layers by their
# resource path, which `resolve_import` maps back.
TREES = [KIT, QML, ROOT / "crates/chilpa-qt-sources/qml", ROOT / "crates/chilpa-qt-controls/qml", ROOT / "crates/chilpa-qt-lyrics/qml",
         ROOT / "crates/chilpa-qt-metadata/qml", ROOT / "crates/chilpa-qt-gallery/qml",
         ROOT / "crates/chilpa-qt-folders/qml", ROOT / "crates/chilpa-qt-ambient/qml", ROOT / "crates/chilpa-qt-mini/qml",
         ROOT / "crates/chilpa-qt-immersive/qml", ROOT / "crates/chilpa-qt-waveform/qml",
         ROOT / "crates/chilpa-qt-artwork/qml", ROOT / "crates/chilpa-qt-about/qml",
         ROOT / "crates/chilpa-qt-stats/qml", ROOT / "crates/chilpa-qt-graphics/qml",
         ROOT / "crates/chilpa-qt-link/qml", ROOT / "crates/chilpa-qt-wizard/qml", ROOT / "crates/chilpa-qt-playlists/qml", ROOT / "crates/chilpa-qt-dsp/qml",
         ROOT / "crates/chilpa-qt-themes/qml", ROOT / "crates/chilpa-qt-query/qml", ROOT / "crates/chilpa-qt-devices/qml",
         ROOT / "crates/chilpa-qt-offline/qml", ROOT / "crates/chilpa-qt-discovery/qml", ROOT / "crates/chilpa-qt-pages/qml",
         ROOT / "crates/chilpa-qt-server-playback/qml", ROOT / "crates/chilpa-qt-tags/qml",
         ROOT / "crates/chilpa-qt-slop-lists/qml", ROOT / "crates/chilpa-qt-servers/qml",
         ROOT / "crates/chilpa-qt-blacklist/qml", ROOT / "crates/chilpa-qt-player/qml", ROOT / "crates/chilpa-qt-drag/qml",
         ROOT / "crates/chilpa-qt-smart-lists/qml", ROOT / "crates/chilpa-qt-queues/qml", ROOT / "crates/chilpa-qt-repertoire/qml",
         ROOT / "crates/chilpa-qt-backdrops/qml", ROOT / "crates/chilpa-qt-details/qml", ROOT / "crates/chilpa-qt-cover-maker/qml",
         ROOT / "crates/chilpa-qt-motion-covers/qml", ROOT / "crates/chilpa-qt-sonic/qml",
         ROOT / "crates/chilpa-qt-mixtapes/qml"]
# Where each tree sits in the binary's resources, for imports across them.
RESOURCES = {"qrc:/qt/qml/app/chilpa/kit/qml/": TREES[0], "qrc:/qt/qml/app/chilpa/qml/": TREES[1],
             "qrc:/qt/qml/app/chilpa/sources/qml/": TREES[2], "qrc:/qt/qml/app/chilpa/controls/qml/": TREES[3],
             "qrc:/qt/qml/app/chilpa/lyrics/qml/": TREES[4], "qrc:/qt/qml/app/chilpa/metadata/qml/": TREES[5],
             "qrc:/qt/qml/app/chilpa/gallery/qml/": TREES[6], "qrc:/qt/qml/app/chilpa/folders/qml/": TREES[7],
             "qrc:/qt/qml/app/chilpa/ambient/qml/": TREES[8],
             "qrc:/qt/qml/app/chilpa/mini/qml/": TREES[9],
             "qrc:/qt/qml/app/chilpa/immersive/qml/": TREES[10],
             "qrc:/qt/qml/app/chilpa/waveform/qml/": TREES[11],
             "qrc:/qt/qml/app/chilpa/artwork/qml/": TREES[12],
             "qrc:/qt/qml/app/chilpa/about/qml/": TREES[13],
             "qrc:/qt/qml/app/chilpa/stats/qml/": TREES[14],
             "qrc:/qt/qml/app/chilpa/graphics/qml/": TREES[15],
             "qrc:/qt/qml/app/chilpa/link/qml/": TREES[16],
             "qrc:/qt/qml/app/chilpa/wizard/qml/": TREES[17],
             "qrc:/qt/qml/app/chilpa/playlists/qml/": TREES[18], "qrc:/qt/qml/app/chilpa/dsp/qml/": TREES[19],
             "qrc:/qt/qml/app/chilpa/themes/qml/": TREES[20],
             "qrc:/qt/qml/app/chilpa/query/qml/": TREES[21], "qrc:/qt/qml/app/chilpa/devices/qml/": TREES[22],
             "qrc:/qt/qml/app/chilpa/offline/qml/": TREES[23],
             "qrc:/qt/qml/app/chilpa/discovery/qml/": TREES[24],
             "qrc:/qt/qml/app/chilpa/pages/qml/": TREES[25],
             "qrc:/qt/qml/app/chilpa/server/playback/qml/": TREES[26],
             "qrc:/qt/qml/app/chilpa/tags/qml/": TREES[27],
             "qrc:/qt/qml/app/chilpa/slop/lists/qml/": TREES[28],
             "qrc:/qt/qml/app/chilpa/servers/qml/": TREES[29],
             "qrc:/qt/qml/app/chilpa/blacklist/qml/": TREES[30],
             "qrc:/qt/qml/app/chilpa/player/qml/": TREES[31],
             "qrc:/qt/qml/app/chilpa/drag/qml/": TREES[32],
             "qrc:/qt/qml/app/chilpa/smart/lists/qml/": TREES[33],
             "qrc:/qt/qml/app/chilpa/queues/qml/": TREES[34],
             "qrc:/qt/qml/app/chilpa/repertoire/qml/": TREES[35],
             "qrc:/qt/qml/app/chilpa/backdrops/qml/": TREES[36],
             "qrc:/qt/qml/app/chilpa/details/qml/": TREES[37],
             "qrc:/qt/qml/app/chilpa/cover/maker/qml/": TREES[38],
             "qrc:/qt/qml/app/chilpa/motion/covers/qml/": TREES[39],
             "qrc:/qt/qml/app/chilpa/sonic/qml/": TREES[40],
             "qrc:/qt/qml/app/chilpa/mixtapes/qml/": TREES[41]}

ORDER = {"Theme": 0, "Primitives": 1, "Components": 2, "Patterns": 3, "Screens": 4, "Main": 5}
# The Gallery is a second window that shows every piece; it sits beside the
# layers, not on top of them, and may use anything but a screen.
GALLERY = "Gallery"


def files():
    return sorted(p for tree in TREES for p in tree.rglob("*.qml"))


def tree_of(path: Path) -> Path:
    return next(tree for tree in TREES if path.resolve().is_relative_to(tree.resolve()))


def resolve_import(path: Path, target: str):
    """Where an import points, as (tree, path inside it), or None when it
    leaves every tree."""
    prefix = next((p for p in RESOURCES if target.startswith(p)), None)
    where = RESOURCES[prefix] / target[len(prefix):] if prefix else path.parent / target
    where = where.resolve()
    for tree in TREES:
        if where.is_relative_to(tree.resolve()):
            return tree, where.relative_to(tree.resolve())
    return None


def layer_of(path: Path):
    rel = path.relative_to(tree_of(path))
    if len(rel.parts) == 1:
        return "Main"
    head = rel.parts[0]
    return head if head in ORDER or head == GALLERY else None


def rel(path: Path) -> str:
    return path.relative_to(ROOT).as_posix()


def pieces(src: str):
    """(kind, text) with kind in code | comment | string, in order."""
    out, i, n, start = [], 0, len(src), 0
    while i < n:
        c = src[i]
        if src.startswith("//", i):
            out.append(("code", src[start:i]))
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(("comment", src[i:j]))
            i = start = j
        elif src.startswith("/*", i):
            out.append(("code", src[start:i]))
            j = src.find("*/", i + 2)
            j = n if j < 0 else j + 2
            out.append(("comment", src[i:j]))
            i = start = j
        elif c in "\"'`":
            out.append(("code", src[start:i]))
            j = i + 1
            while j < n and src[j] != c:
                j += 2 if src[j] == "\\" else 1
            out.append(("string", src[i : j + 1]))
            i = start = j + 1
        else:
            i += 1
    out.append(("code", src[start:]))
    return out


def without_comments(src: str) -> str:
    """The source with every comment blanked out, line numbers kept."""
    return "".join(re.sub(r"[^\n]", " ", t) if k == "comment" else t for k, t in pieces(src))


def code_only(src: str) -> str:
    """Comments and strings blanked out, line numbers kept. Strings become
    empty quotes so an assignment still reads as one."""
    out = []
    for kind, text in pieces(src):
        if kind == "code":
            out.append(text)
        elif kind == "string":
            out.append('""' + re.sub(r"[^\n]", "", text[2:]))
        else:
            out.append(re.sub(r"[^\n]", " ", text))
    return "".join(out)


def effective_lines(src: str) -> int:
    return sum(1 for line in without_comments(src).split("\n") if line.strip())
