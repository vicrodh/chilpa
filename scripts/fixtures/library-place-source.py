#!/usr/bin/python3
"""A source whose saved records and tracks join the library, with one stream for them all."""
import json
import sys
import threading

RECORDS = 240
output = threading.Lock()
with open("/plugin/stream-base.json") as configuration:
    stream_base = json.load(configuration)


def record(at):
    return dict(kind="album", ref=f"album:{at}", title=f"Remote record {at:03d}", artist=f"Remote {at:03d}", tracks=1, year=1990)


def track(at):
    return dict(kind="track", ref=f"track:{at}", title=f"Remote song {at:03d}", artist=f"Remote {at:03d}", album=f"Remote record {at:03d}",
                album_ref=f"album:{at}", track_number=1, duration_ms=60000)


def answer(request):
    method, params = request.get("method"), request.get("params") or {}
    if method == "initialize":
        result = dict(protocol=1, capabilities=dict(pages=True, home=True, library=["albums", "tracks"]))
    elif method == "library.list":
        rows = [(track if params.get("kind") == "tracks" else record)(at) for at in range(RECORDS)]
        first = int(params.get("offset") or 0)
        result = dict(items=rows[first:first + int(params.get("limit") or RECORDS)], total=RECORDS)
    elif method in ("page.get", "album.get"):
        at = int(params["ref"].split(":")[1]) if params.get("ref", "").startswith("album:") else 0
        result = dict(header=record(at), album=record(at), tracks=[track(at)], shelves=[])
    elif method == "track.resolve":
        # No bits nor rate: they are measured when the stream opens.
        result = dict(url=stream_base + "/" + params["ref"].split(":")[1] + ".wav", format=dict(codec="wav"))
    else:
        result = {}
    with output:
        print(json.dumps(dict(jsonrpc="2.0", id=request["id"], result=result)), flush=True)


for line in sys.stdin:
    request = json.loads(line)
    if "id" in request:
        threading.Thread(target=answer, args=(request,)).start()
