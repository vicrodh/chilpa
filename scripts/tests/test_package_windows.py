"""What a Windows build must have before it is packaged."""
import importlib.util
from pathlib import Path
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
spec = importlib.util.spec_from_file_location("package_windows", SCRIPTS / "package-windows.py")
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)


class StagingTests(unittest.TestCase):
    def stage(self, host):
        with tempfile.TemporaryDirectory() as directory:
            deployed, staging = Path(directory) / "deployed", Path(directory) / "staging"
            for name in package.REQUIRED:
                (deployed / name).parent.mkdir(parents=True, exist_ok=True)
                (deployed / name).write_bytes(b"program")
            (deployed / "chilpa-asio-host32.exe").write_bytes(host)
            staging.mkdir()
            package.stage(deployed, staging, SCRIPTS.parent, "6.0.0")
            return (staging / "chilpa-asio-host32.exe").read_bytes()

    def test_the_32_bit_host_carries_its_runtime(self):
        self.assertEqual(self.stage(b"KERNEL32.dll"), b"KERNEL32.dll")
        with self.assertRaisesRegex(SystemExit, "x86 Visual C"):
            self.stage(b"KERNEL32.dll\0VCRUNTIME140.dll")


if __name__ == "__main__":
    unittest.main()
