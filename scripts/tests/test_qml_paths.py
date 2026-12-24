"""The QML checks name a file the same way on every system."""
import sys
import unittest
from pathlib import Path, PureWindowsPath
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/lint"))
import qmllib  # noqa: E402


class PathNames(unittest.TestCase):
    def test_a_windows_path_is_named_with_slashes(self):
        with mock.patch.object(qmllib, "ROOT", PureWindowsPath("D:/a/chilpa")):
            name = qmllib.rel(PureWindowsPath("D:/a/chilpa/crates/chilpa-qt-gallery/qml/Gallery/Gallery.qml"))
        self.assertEqual(name, "crates/chilpa-qt-gallery/qml/Gallery/Gallery.qml")


if __name__ == "__main__":
    unittest.main()
