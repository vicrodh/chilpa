#!/usr/bin/env python3
"""Run a QML test with every shell crate's tree staged locally.

The trees import each other by their resource path, which only exists
inside the built binary. This copies them to a scratch directory, points
those imports at the copies, and runs the named tests there with every
crate's test doubles on the import path.

    run_qml.py <name> [<name> ...]     # tst_<name>.qml, in whichever crate
"""
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

root = pathlib.Path(__file__).resolve().parents[3]
# Each shell crate and where its QML sits in the binary's resources.
CRATES = {
    "chilpa-qt-kit": "qrc:/qt/qml/app/chilpa/kit/qml/",
    "chilpa-qt": "qrc:/qt/qml/app/chilpa/qml/",
    "chilpa-qt-sources": "qrc:/qt/qml/app/chilpa/sources/qml/",
    "chilpa-qt-devices": "qrc:/qt/qml/app/chilpa/devices/qml/",
    "chilpa-qt-offline": "qrc:/qt/qml/app/chilpa/offline/qml/",
    "chilpa-qt-server-playback": "qrc:/qt/qml/app/chilpa/server/playback/qml/",
    "chilpa-qt-servers": "qrc:/qt/qml/app/chilpa/servers/qml/",
    "chilpa-qt-controls": "qrc:/qt/qml/app/chilpa/controls/qml/",
    "chilpa-qt-lyrics": "qrc:/qt/qml/app/chilpa/lyrics/qml/",
    "chilpa-qt-metadata": "qrc:/qt/qml/app/chilpa/metadata/qml/",
    "chilpa-qt-gallery": "qrc:/qt/qml/app/chilpa/gallery/qml/",
    "chilpa-qt-folders": "qrc:/qt/qml/app/chilpa/folders/qml/",
    "chilpa-qt-ambient": "qrc:/qt/qml/app/chilpa/ambient/qml/",
    "chilpa-qt-mini": "qrc:/qt/qml/app/chilpa/mini/qml/",
    "chilpa-qt-immersive": "qrc:/qt/qml/app/chilpa/immersive/qml/",
    "chilpa-qt-player": "qrc:/qt/qml/app/chilpa/player/qml/",
    "chilpa-qt-drag": "qrc:/qt/qml/app/chilpa/drag/qml/",
    "chilpa-qt-waveform": "qrc:/qt/qml/app/chilpa/waveform/qml/",
    "chilpa-qt-graphics": "qrc:/qt/qml/app/chilpa/graphics/qml/",
    "chilpa-qt-artwork": "qrc:/qt/qml/app/chilpa/artwork/qml/",
    "chilpa-qt-about": "qrc:/qt/qml/app/chilpa/about/qml/",
    "chilpa-qt-stats": "qrc:/qt/qml/app/chilpa/stats/qml/",
    "chilpa-qt-tags": "qrc:/qt/qml/app/chilpa/tags/qml/",
    "chilpa-qt-blacklist": "qrc:/qt/qml/app/chilpa/blacklist/qml/",
    "chilpa-qt-queues": "qrc:/qt/qml/app/chilpa/queues/qml/",
    "chilpa-qt-smart-lists": "qrc:/qt/qml/app/chilpa/smart/lists/qml/",
    "chilpa-qt-sonic": "qrc:/qt/qml/app/chilpa/sonic/qml/",
    "chilpa-qt-mixtapes": "qrc:/qt/qml/app/chilpa/mixtapes/qml/",
    "chilpa-qt-slop-lists": "qrc:/qt/qml/app/chilpa/slop/lists/qml/",
    "chilpa-qt-repertoire": "qrc:/qt/qml/app/chilpa/repertoire/qml/",
    "chilpa-qt-details": "qrc:/qt/qml/app/chilpa/details/qml/",
    "chilpa-qt-backdrops": "qrc:/qt/qml/app/chilpa/backdrops/qml/",
    "chilpa-qt-cover-maker": "qrc:/qt/qml/app/chilpa/cover/maker/qml/",
    "chilpa-qt-motion-covers": "qrc:/qt/qml/app/chilpa/motion/covers/qml/",
    "chilpa-qt-link": "qrc:/qt/qml/app/chilpa/link/qml/",
    "chilpa-qt-query": "qrc:/qt/qml/app/chilpa/query/qml/",
    "chilpa-qt-playlists": "qrc:/qt/qml/app/chilpa/playlists/qml/",
    "chilpa-qt-wizard": "qrc:/qt/qml/app/chilpa/wizard/qml/",
    "chilpa-qt-themes": "qrc:/qt/qml/app/chilpa/themes/qml/",
}

with tempfile.TemporaryDirectory(prefix="chilpa-shared-qml-") as directory:
    stage = pathlib.Path(directory)
    for crate in CRATES:
        for part in ["qml", "tests/qml"]:
            if (root / "crates" / crate / part).is_dir():
                shutil.copytree(root / "crates" / crate / part, stage / "crates" / crate / part)
    shutil.copytree(root / "crates/chilpa-qt-kit/assets", stage / "crates/chilpa-qt-kit/assets")
    # The test translator reads the shipped catalogs from beside itself.
    shutil.copytree(root / "crates/chilpa-i18n/translations", stage / "crates/chilpa-qt-kit/tests/qml/imports/app/chilpa/kit/translations")
    for path in stage.rglob("*.qml"):
        text = path.read_text()
        for crate, prefix in CRATES.items():
            text = text.replace(prefix, (stage / "crates" / crate / "qml").as_uri() + "/")
        text = text.replace("qrc:/qt/qml/app/chilpa/kit/assets/", (stage / "crates/chilpa-qt-kit/assets").as_uri() + "/")
        path.write_text(text)
    imports = [str(found) for found in sorted(stage.glob("crates/*/tests/qml/imports"))]
    # I give the complete shell doubles priority over the kit's minimal module.
    shell_imports = str(stage / "crates/chilpa-qt/tests/qml/imports")
    imports.remove(shell_imports)
    imports.append(shell_imports)
    for test in sys.argv[1:]:
        candidates = list(stage.glob("crates/*/tests/qml/tst_" + test + ".qml"))
        if len(candidates) != 1:
            raise SystemExit("Expected one test: " + test)
        command = ["/usr/lib64/qt6/bin/qmltestrunner", "-platform", "offscreen"]
        for found in imports:
            command += ["-import", found]
        subprocess.run(command + ["-input", str(candidates[0])], check=True, env=dict(os.environ, QML_XHR_ALLOW_FILE_READ="1"))
