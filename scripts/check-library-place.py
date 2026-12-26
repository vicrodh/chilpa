#!/usr/bin/env python3
"""Play from the unified library and check that its page keeps its place.

Usage: scripts/check-library-place.py PATH_TO_CHILPA_QT [LOG]
The profile is disposable, with a session bus of its own. What plays goes to a
file, and the sound devices are out of the application's reach: a setting it
does not read would fall back to a real one. The source's streams open late, as one on a slow line does.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time

PLUGIN = "app.test.place"
OPENS_AFTER = 5.0
root = Path(__file__).resolve().parent / "fixtures"


def chunk(kind, data):
    return kind + struct.pack("<I", len(data)) + data + b"\0" * (len(data) % 2)


def wave(rate, seconds, **info):
    """Silence, with the names a local file is filed under."""
    names = b"INFO" + b"".join(chunk(key.encode(), value.encode() + b"\0") for key, value in info.items())
    body = b"WAVE" + chunk(b"fmt ", struct.pack("<HHIIHH", 1, 2, rate, rate * 4, 4, 16)) + chunk(b"LIST", names)
    return chunk(b"RIFF", body + chunk(b"data", b"\0" * (rate * 4 * seconds)))


class Streams(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    # One rate per record: each play measures something the library did not know.
    rates = (44100, 48000, 88200, 96000)
    opened = {}

    def do_GET(self):
        at = self.path.split("/")[-1].split(".")[0]
        if at not in self.opened:
            self.opened[at] = wave(self.rates[len(self.opened) % 4], 60)
            # Every second record is played from its page, and opens late.
            time.sleep(OPENS_AFTER if len(self.opened) % 2 == 0 else 0)
        body = self.opened[at]
        first, last = 0, len(body) - 1
        wanted = self.headers.get("Range", "").removeprefix("bytes=").partition("-")
        if wanted[1]:
            first, last = int(wanted[0] or 0), min(int(wanted[2] or last), last)
        self.send_response(206 if wanted[1] else 200)
        self.send_header("Content-Type", "audio/wav")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(last - first + 1))
        if wanted[1]:
            self.send_header("Content-Range", f"bytes {first}-{last}/{len(body)}")
        self.end_headers()
        try:
            self.wfile.write(body[first:last + 1])
        except (BrokenPipeError, ConnectionResetError):
            pass

    def log_message(self, *_):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Streams)
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory(prefix="chilpa-library-place-") as directory:
    profile = Path(directory)
    plugins = profile / "data/chilpa/plugins"
    for name in ("config/chilpa", "cache", "runtime", "data/chilpa/plugins/.integration", f"data/chilpa/plugins/{PLUGIN}"):
        (profile / name).mkdir(parents=True)
    (profile / "runtime").chmod(0o700)
    (profile / "config/chilpa/settings.conf").write_text(
        "output = file:capture\nintegrations.musicbrainz.enabled = false\nintegrations.lastfm.enabled = false\nlanguage = en\n")
    capabilities = [dict(type="register_source"), dict(type="network", domains=["127.0.0.1"])]
    approval = dict(kind="source", runtime="process", capabilities=capabilities)
    (plugins / PLUGIN / "manifest.json").write_text(json.dumps(dict(approval, id=PLUGIN, name="Place fixture", version="1.0.0", api_version=1)))
    (plugins / PLUGIN / "stream-base.json").write_text(json.dumps(f"http://127.0.0.1:{server.server_port}"))
    shutil.copyfile(root / "library-place-source.py", plugins / PLUGIN / "plugin")
    (plugins / PLUGIN / "plugin").chmod(0o755)
    (plugins / "approvals.json").write_text(json.dumps({PLUGIN: dict(approval, auth=None)}))
    (plugins / ".integration" / f"{PLUGIN}.json").write_text(json.dumps(dict(integrate_albums=True, integrate_tracks=True)))
    # They sort after the source's, so the place looked at is the same card.
    for folder in ("first", "second"):
        for at in range(20):
            record = profile / "music" / folder / f"{at:02d}"
            record.mkdir(parents=True)
            (record / "01.wav").write_bytes(wave(44100, 1, INAM=f"Song {at}", IART=f"Zone {folder} {at:02d}", IPRD=f"Zone {folder} {at:02d}"))
    smoke = profile / "library-place.qml"
    smoke.write_text((root / "library-place.qml").read_text().replace('property string music: ""', "property string music: " + json.dumps(str(profile / "music"))))
    outside = ("DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER", "PIPEWIRE_REMOTE")
    environment = {key: value for key, value in os.environ.items() if not key.startswith("CHILPA_") and key not in outside}
    environment.update(XDG_CONFIG_HOME=str(profile / "config"), XDG_DATA_HOME=str(profile / "data"), XDG_CACHE_HOME=str(profile / "cache"),
                       XDG_RUNTIME_DIR=str(profile / "runtime"), QT_QPA_PLATFORM="offscreen", CHILPA_RENDERER="software",
                       CHILPA_QML_SMOKE=str(smoke), CHILPA_SECOND_INSTANCE="1", CHILPA_CAPTURE_REALTIME="1")
    result = subprocess.run(["timeout", "--signal=TERM", "--kill-after=2s", "110s", "bwrap", "--dev-bind", "/", "/", "--tmpfs", "/dev/snd", "--die-with-parent", "dbus-run-session", "--", str(Path(sys.argv[1]).resolve(strict=True))],
                            env=environment, cwd=profile, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
if len(sys.argv) > 2:
    Path(sys.argv[2]).write_text(result.stdout)
print("\n".join(line for line in result.stdout.splitlines() if "SMOKE" in line or "Error:" in line))
errors = ("SMOKE FAIL", "ReferenceError:", "TypeError:", "QQmlApplicationEngine failed", "is not a type", "route_fell_back")
if result.returncode or any(error in result.stdout for error in errors) or "SMOKE library place completed failures=0" not in result.stdout:
    sys.exit(1)
