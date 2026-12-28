#!/usr/bin/env python3
"""Turn Moods on in the real window and measure how long the first mix takes.

Usage: scripts/check-moods-first-mix.py BINARY PLUGIN_ZIP OUTPUT_FOLDER [options]

The profile is a scratch one and the music is made here, never anyone's: the
clock counts, not how good the moods are. What plays goes to a file and the
machine's sound is out of reach (`soundless`). The plugin's package is served
from this computer; its models come from where they are published. A profile
kept with `--profile` has them already.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import threading
import zipfile

import soundless

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("binary", type=Path)
parser.add_argument("package", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--tracks", type=int, default=400, help="how many tracks to make")
parser.add_argument("--seconds", type=int, default=210, help="how long each one is")
parser.add_argument("--faster", action="store_true", help="hear with more cores")
parser.add_argument("--profile", type=Path, help="a scratch profile to go on with; kept at the end")
parser.add_argument("--pages", action="store_true", help="wait until all is heard and save the pages too")
parser.add_argument("--sizes", default="1280x800", help="sizes of the window for the pages, as 360x740,1280x800")
parser.add_argument("--scale", default="1")
parser.add_argument("--language", default="en")
parser.add_argument("--theme", default="")
args = parser.parse_args()

output = args.output.resolve()
output.mkdir(parents=True, exist_ok=True)
profile = (args.profile or output / "profile").resolve()
for name in ("config/chilpa", "cache", "runtime", "data/chilpa/plugins/.repositories", "music"):
    (profile / name).mkdir(parents=True, exist_ok=True)
(profile / "runtime").chmod(0o700)
fonts = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "fonts"
if fonts.is_dir() and not (profile / "data/fonts").exists():
    (profile / "data/fonts").symlink_to(fonts.resolve(), target_is_directory=True)

FAMILIES = [("Slow Harbour", 62, 0.8, 0.02), ("Paper Lanterns", 84, 1.0, 0.08), ("Low Meridian", 104, 1.6, 0.2),
            ("The Quiet Mills", 126, 2.4, 0.4), ("Copper Tides", 152, 4.0, 0.7)]


def song(at):
    """One track: chords over a beat, slower or faster, softer or harsher."""
    artist, tempo, drive, drums = FAMILIES[at % len(FAMILIES)]
    record = at // (len(FAMILIES) * 10)
    folder = profile / "music" / artist / f"Record {record + 1}"
    file = folder / f"{at // len(FAMILIES) % 10 + 1:02d}.flac"
    if file.exists():
        return
    folder.mkdir(parents=True, exist_ok=True)
    cover = folder / "cover.jpg"
    if at // len(FAMILIES) % 10 == 0:
        hue = (at * 47) % 360
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "gradients=s=600x600:c0=0x203040:c1=0xd08050:seed=%d" % (at + 1),
                        "-vf", f"hue=h={hue}", "-frames:v", "1", str(cover)], check=True)
    root = 98 * 2 ** ((at * 5 % 12) / 12)
    third = 1.189 if at % 2 else 1.26
    beat = 60 / (tempo + at % 7)
    chord = "+".join(f"sin(2*PI*{root * note:.3f}*t*(1+0.335*mod(floor(t/{beat * 4:.4f}),2)))" for note in (1, third, 1.498))
    wave = f"0.35*tanh({drive}*({chord}))+{drums}*(random(0)-0.5)*exp(-18*mod(t,{beat:.4f}))"
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", f"aevalsrc={wave.replace(',', chr(92) + ',')}:s=44100:d=20,aloop=-1:size=882000", "-t", str(args.seconds),
                    "-metadata", f"title={artist.split()[-1]} number {at // len(FAMILIES) + 1}", "-metadata", f"artist={artist}",
                    "-metadata", f"album_artist={artist}", "-metadata", f"album=Record {record + 1}", "-metadata", f"track={at // len(FAMILIES) % 10 + 1}",
                    "-sample_fmt", "s16", str(file)], check=True)


with ThreadPoolExecutor(4) as makers:
    list(makers.map(song, range(args.tracks)))

package = args.package.read_bytes()
digest = hashlib.sha256(package).hexdigest()
with zipfile.ZipFile(args.package) as packed:
    manifest = json.loads(packed.read(min((name for name in packed.namelist() if name.endswith("manifest.json")), key=len)))


class Catalog(BaseHTTPRequestHandler):
    def do_GET(self):
        body = package if self.path == "/package" else index
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Catalog)
address = f"http://127.0.0.1:{server.server_port}"
offered = dict(package=address + "/package", sha256=digest, package_bytes=len(package))
index = json.dumps(dict(version=1, plugins=[dict(offered, id=manifest["id"], name=manifest["name"], repository="https://example.org/mood",
    version=manifest["version"], description=manifest.get("description", ""), author="", api=dict(min=1, max=1), kind=manifest["kind"],
    permissions=manifest["capabilities"], extra_bytes=21_112_394, packages={f"linux-{platform.machine()}": offered})])).encode()
threading.Thread(target=server.serve_forever, daemon=True).start()

plugins = profile / "data/chilpa/plugins"
(plugins / ".repositories/repositories.json").write_text(json.dumps(dict(native_catalog=address + "/index.json")))
version = re.search(r'^version = "(.*)"', (Path(__file__).resolve().parents[1] / "Cargo.toml").read_text(), re.M).group(1)
wanted = {"output": "file:capture", "integrations.musicbrainz.enabled": "false", "integrations.lastfm.enabled": "false",
          "language": args.language, "onboarding.seenVersion": version, "moods.speed": "faster" if args.faster else "quiet"}
if args.theme:
    wanted["appearance.theme"] = args.theme
settings = profile / "config/chilpa/settings.conf"
kept = [line for line in (settings.read_text().splitlines() if settings.exists() else []) if line.split(" = ")[0] not in wanted]
settings.write_text("\n".join(kept + [f"{key} = {value}" for key, value in wanted.items()]) + "\n")

shots = output / "shots"
shots.mkdir(exist_ok=True)
fixture = (Path(__file__).resolve().parent / "fixtures/moods.qml").read_text()
sizes = [[int(side) for side in size.split("x")] for size in args.sizes.split(",")]
for name, value in (("string music", str(profile / "music")), ("string shots", str(shots)), ("int tracks", args.tracks),
                    ("bool toTheEnd", args.pages), ("var sizes", sizes)):
    fixture, times = re.subn(rf"(property {name}: ).*", lambda found: found.group(1) + json.dumps(value), fixture, count=1)
    assert times == 1, name
smoke = profile / "moods.qml"
smoke.write_text(fixture)
# A screen as large as the largest size: the platform's own is 800 by 800.
screen = profile / "screen.json"
screen.write_text(json.dumps(dict(screens=[dict(name="made", x=0, y=0, width=2000, height=1400, logicalDpi=96, logicalBaseDpi=96, dpr=1)])))
environment = soundless.environment(profile, QT_QPA_PLATFORM=f"offscreen:configfile={screen}", CHILPA_RENDERER="software", CHILPA_QML_SMOKE=str(smoke),
                                    CHILPA_SECOND_INSTANCE="1", CHILPA_CAPTURE_REALTIME="1", QT_SCALE_FACTOR=args.scale)
result = subprocess.run(["timeout", "--signal=TERM", "--kill-after=2s", "1560s", *soundless.command(str(args.binary.resolve(strict=True)))],
                        env=environment, cwd=profile, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
(output / "moods.log").write_text(result.stdout)
print("\n".join(line for line in result.stdout.splitlines() if "SMOKE" in line or "Error:" in line))
if not args.profile:
    shutil.rmtree(profile)
errors = ("SMOKE FAIL", "ReferenceError:", "TypeError:", "QQmlApplicationEngine failed", "is not a type")
if result.returncode or any(error in result.stdout for error in errors) or "SMOKE moods completed" not in result.stdout:
    print(f"FAILED: the application ended with {result.returncode}")
    sys.exit(1)
