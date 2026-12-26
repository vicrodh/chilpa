"""Run the application under check out of reach of the machine's sound.

A setting it does not read, or an output that is not there, makes it fall
back to the system's own: a real device. Inside, there is none to fall to.
"""
import os
from pathlib import Path

# What leads to the session's display, bus or sound server.
OUTSIDE = ("DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER", "PULSE_RUNTIME_PATH",
           "PIPEWIRE_REMOTE", "PIPEWIRE_RUNTIME_DIR")
# The cards, and the sockets of a sound server that serves the whole system.
SOUND = ("/dev/snd", "/run/pipewire", "/run/pulse")


def environment(profile, **own):
    """This environment without the session's, on the folders of `profile`."""
    kept = {key: value for key, value in os.environ.items() if not key.startswith("CHILPA_") and key not in OUTSIDE}
    kept.update(XDG_CONFIG_HOME=str(profile / "config"), XDG_DATA_HOME=str(profile / "data"),
                XDG_CACHE_HOME=str(profile / "cache"), XDG_RUNTIME_DIR=str(profile / "runtime"))
    kept.update(own)
    return kept


def command(*arguments):
    """`arguments` with the sound hidden and a session bus of their own."""
    hidden = [word for place in SOUND if Path(place).is_dir() for word in ("--tmpfs", place)]
    return ["bwrap", "--dev-bind", "/", "/", *hidden, "--die-with-parent", "dbus-run-session", "--", *arguments]
