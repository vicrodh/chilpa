# Requirements

What Chilpa needs to run, by system. To build it yourself, see [BUILDING.md](../BUILDING.md).

## Linux

- An x86_64 or ARM64 processor. The Flatpak is x86_64 only.
- glibc 2.39 or newer for the AppImage, tarball and install script: Ubuntu 24.04, Fedora 40, Debian 13 or newer.
- The install script also needs curl, and Python 3 or jq.
- The AppImage, the DEB and RPM packages and the Flatpak bundle Qt. The tarball uses your system's: Qt 6.11 or newer with Qt Quick, ALSA, PulseAudio, D-Bus, SQLite and OpenSSL 3.
- The Flatpak uses the KDE 6.11 runtime from Flathub.
- Audio goes out through PipeWire, PulseAudio, JACK or ALSA directly.
- Process plugins run in a `bubblewrap` sandbox. It needs unprivileged user namespaces turned on and Chilpa running as a normal user, not root. WASM plugins need nothing extra.

## macOS

- Apple Silicon or Intel.
- macOS 14 or newer. A bundled library can raise that minimum; the exact minimum is in the app's `Info.plist` and the release manifest.
- Audio goes out through Core Audio.
- Process plugins run under Seatbelt, which comes with the system.
- The app is not notarized. The first time macOS refuses to open it, run `xattr -dr com.apple.quarantine ~/Applications/Chilpa.app` once.

## Windows

- Windows 10 or 11, x86_64.
- The MSI installs for your user into `%LOCALAPPDATA%\Programs\Chilpa` without administrator rights. The portable ZIP runs from any folder.
- Audio goes out through WASAPI or ASIO.
- The builds are not code-signed yet, so SmartScreen asks before the first start.

## Network

Chilpa plays local files without a network. See [Privacy and offline use](privacy.md) for optional online features and how to turn each one off.
