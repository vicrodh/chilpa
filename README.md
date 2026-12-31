<a href="https://chilpa.app"><img src="assets/logo.png" alt="Chilpa logo" title="Chilpa" align="right" height="80" /></a>

# Chilpa Music

<p>
  <a href="https://github.com/vicrodh/chilpa/releases"><img src="https://img.shields.io/github/v/release/vicrodh/chilpa?style=for-the-badge&color=0b0b0b&labelColor=333" alt="Release" /></a>
  <a href="https://github.com/vicrodh/chilpa/releases"><img src="https://img.shields.io/github/downloads/vicrodh/chilpa/total?style=for-the-badge&color=0b0b0b&labelColor=333" alt="Total downloads" /></a>
  <a href="https://github.com/vicrodh/chilpa/actions/workflows/checks.yml"><img src="https://img.shields.io/github/actions/workflow/status/vicrodh/chilpa/checks.yml?branch=main&style=for-the-badge&label=CI&labelColor=333" alt="CI status" /></a>
  <a href="https://github.com/vicrodh/chilpa/releases"><img src="https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-0b0b0b?style=for-the-badge&labelColor=333" alt="Platforms: Linux, macOS and Windows" /></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-1.96-0b0b0b?style=for-the-badge&logo=rust&labelColor=333" alt="Rust 1.96" /></a>
  <a href="https://www.qt.io"><img src="https://img.shields.io/badge/Qt-6.11-0b0b0b?style=for-the-badge&logo=qt&labelColor=333" alt="Qt 6.11" /></a>
  <a href="https://techforpalestine.org/learn-more"><img height="28" src="assets/badge-palestine.svg" alt="Stand with Palestine" /></a>
</p>

A Hi-Fi music player. Bit-perfect. Multi Platform. Multi Source

I took the name **Chilpa** from *chilpatl*, a Classical Nahuatl word for a
**red wasp or hornet** (*avispa roja / avispón*).

And yes, it is the spiritual successor of [QBZ](https://github.com/vicrodh/qbz).

## Installation

On Linux and macOS, one line installs or updates Chilpa for your user:

```sh
curl -fsSL --proto '=https' https://chilpa.app/install.sh | bash
```

<!-- downloads:start -->
### Linux

<table>
<tr><th align="left" valign="top">Package&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;</th><th align="left" width="9999">Download</th></tr>
<tr><td valign="top">AppImage</td><td width="9999"><a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-x86_64.AppImage">x86_64</a> · <a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-aarch64.AppImage">ARM64</a></td></tr>
<tr><td valign="top">Tarball</td><td width="9999"><a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/chilpa-0.1.6-linux-x86_64.tar.gz">x86_64</a> · <a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/chilpa-0.1.6-linux-aarch64.tar.gz">ARM64</a></td></tr>
<tr><td valign="top">Debian, Ubuntu</td><td width="9999">
<a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/chilpa_0.1.6_amd64.deb">x86_64</a> · <a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/chilpa_0.1.6_arm64.deb">ARM64</a>
<details><summary>Package repository, updated with apt</summary>

```bash
sudo curl -fsSL https://pkgs.chilpa.app/chilpa.gpg \
  -o /usr/share/keyrings/chilpa.gpg
echo "deb [signed-by=/usr/share/keyrings/chilpa.gpg]" \
  "https://pkgs.chilpa.app/apt stable main" \
  | sudo tee /etc/apt/sources.list.d/chilpa.list
sudo apt update && sudo apt install chilpa
```

</details>
</td></tr>
<tr><td valign="top">Fedora, RHEL, openSUSE</td><td width="9999">
<a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/chilpa-0.1.6-1.x86_64.rpm">x86_64</a> · <a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/chilpa-0.1.6-1.aarch64.rpm">ARM64</a>
<details><summary>Package repository, updated with dnf or zypper</summary>

```bash
# Fedora, RHEL
sudo curl -fsSL https://pkgs.chilpa.app/chilpa.repo \
  -o /etc/yum.repos.d/chilpa.repo
sudo dnf install chilpa

# openSUSE
sudo zypper addrepo https://pkgs.chilpa.app/chilpa.repo
sudo zypper --gpg-auto-import-keys refresh \
  && sudo zypper install chilpa
```

</details>
</td></tr>
<tr><td valign="top">Arch (AUR)</td><td width="9999"><code>yay -S chilpa-bin</code></td></tr>
<tr><td valign="top">Gentoo</td><td width="9999"><code>emerge media-sound/chilpa-bin</code> from the <a href="https://github.com/vicrodh/chilpa-overlay">Chilpa overlay</a></td></tr>
<tr><td valign="top">Flatpak (x86_64)</td><td width="9999">
<a href="https://pkgs.chilpa.app/flatpak/app.chilpa.Chilpa.flatpakref">.flatpakref</a> · <a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-x86_64.flatpak">bundle</a>
<details><summary>Install from the command line</summary>

```bash
flatpak install --user \
  https://pkgs.chilpa.app/flatpak/app.chilpa.Chilpa.flatpakref
```

</details>
</td></tr>
</table>

### macOS

<table>
<tr><th align="left" valign="top">Package&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;</th><th align="left" width="9999">Download</th></tr>
<tr><td valign="top">DMG</td><td width="9999"><a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-macos-aarch64.dmg">Apple Silicon</a> · <a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-macos-x86_64.dmg">Intel</a></td></tr>
<tr><td valign="top">ZIP</td><td width="9999"><a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-macos-aarch64.zip">Apple Silicon</a> · <a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-macos-x86_64.zip">Intel</a></td></tr>
</table>

If macOS refuses to open the app, run `xattr -dr com.apple.quarantine ~/Applications/Chilpa.app` once.

### Windows

<table>
<tr><th align="left" valign="top">Package&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;</th><th align="left" width="9999">Download</th></tr>
<tr><td valign="top">MSI installer</td><td width="9999"><a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-windows-x86_64.msi">x86_64</a></td></tr>
<tr><td valign="top">Portable ZIP</td><td width="9999"><a href="https://github.com/vicrodh/chilpa/releases/download/v0.1.6/Chilpa-0.1.6-windows-x86_64.zip">x86_64</a></td></tr>
</table>

The installer needs no administrator rights. The builds are not code-signed yet, so SmartScreen asks before the first start.
<!-- downloads:end -->

Signing keys, checksums, uninstalling and where your data lives:
[INSTALL.md](INSTALL.md).

## Features

- Local music libraries, album editions, CDs and supported disc images.
- All the formats that matters, FLAC, WAV, ALAC, DSD, DFF, and also the others Mp3, ogg, etc; CUE sheets support, SACD images: covered.
- **Unified library**: browse all your libraries as one (local, self-hosted, and streaming services through plugins).
- Multiple queues, playlists, search and source-aware library browsing.
- **Labels**: browse the library by the label that released each album.
- **Blacklist**: hide artists, albums and genres everywhere, whatever source they come from.
- **Smart playlists** that choose their tracks by rules.
- **Genres**: a genre tree of Chilpa's own, several levels deep, where a style
  can sit under more than one parent, with an image for 1,182 genres. Your own
  genre tags stay reachable, and composers and compositions open classical
  music by work.
- **Refine**: narrow the library with conditions on artist, genre, year,
  composer, label, rating, quality, source, etc. Save queries, load queries, play with the library, it's yours.
- **Listening stats**, local only, keep track of listening, visual features like
  listening clock, lapse compare and export to CSV or a PNG image.
- **Self-Hosted-Aware** Compatible with most common self-hosted servers: Jellyfin, Subsonic, Plex, NAS, SMB, etc.
- **Streaming services**: access most streaming services through the plugin system without needing another app.
- Audio output that reports its actual format and processing state.
- Synchronized lyrics, translations and immersive views that react to audio.
- **Plugins** add sources and features: radio, podcasts, DSP presets and a
  graphic EQ, playlist import and local mood analysis, from the official
  catalog, the third-party catalog or any other. See [Plugins](#plugins).
- **DAP Sync** Sync DAPs or phones with the music library, track changes, multistorages, multi devices.
- **A command line**, as if Vim and the Quake console had a child. Press `:`
  to open it. Try it :)
- Configurable **keyboard shortcuts** and keyboard navigation.
- **Multilingual** English, Spanish, German, French, Dutch, Portuguese, Russian, Japanese and Traditional Chinese. Corrections from native speakers are welcome.

## Screenshots

<img width="100%" alt="Chilpa's Home, in the dark theme on the left and the light theme on the right" src="assets/captures/01_home.png" />

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/captures/02_bit-perfect_dark.png" />
        <img alt="A queue with the route of the current track" src="assets/captures/02_bit-perfect_light.png" />
      </picture>
      Queues, and the route of the current track: DSD256 played natively through ALSA, bit-perfect.
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/captures/03_hifi_wizard_dark.png" />
        <img alt="The HiFi Wizard reviewing a DAC's configuration" src="assets/captures/03_hifi_wizard_light.png" />
      </picture>
      The HiFi Wizard prepares the PipeWire and WirePlumber files for a DAC. Chilpa never writes them; you review and apply them.
    </td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/captures/04_artist_page_dark.png" />
        <img alt="An artist page" src="assets/captures/04_artist_page_light.png" />
      </picture>
      An artist page: popular tracks with their format, the latest release, labels and similar artists.
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/captures/05_refine_dark.png" />
        <img alt="The library narrowed with Refine" src="assets/captures/05_refine_light.png" />
      </picture>
      Refine narrows the library by artist, genre, year, composer, label, rating, quality and more.
      Full size: <a href="assets/captures/05_refine_dark.png">dark</a> · <a href="assets/captures/05_refine_light.png">light</a>.
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img alt="The immersive view with synchronized lyrics" src="assets/captures/06_immersive_lyrics.png" />
      The immersive view with synchronized lyrics.
    </td>
    <td width="50%">
      <img alt="Offline mode in Settings" src="assets/captures/07_offline_mode.png" />
      Offline mode blocks every network request; local playback and cached content keep working.
    </td>
  </tr>
</table>

## Plugins

Install them from **Settings > Plugins**: press **Install**, switch the plugin on and approve the permissions it declares.

The [official catalog](https://github.com/vicrodh/chilpa-plugins) is built in and works offline. The [third-party catalog](https://github.com/vicrodh/chilpa-3rd-party-plugins) lists plugins by independent authors, tagged **Third-party**, and its README has the rules. Any other catalog can be added by URL, and **Install from ZIP…** takes a package downloaded by hand.

The plugins, how they run and how to write one: [docs/plugins.md](docs/plugins.md).

## Documentation

- [Requirements](docs/requirements.md)
- [Build from source](BUILDING.md)
- [Plugins](docs/plugins.md)
  - [Plugin SDK](docs/plugin-sdk.md)
  - [Third-party plugins](docs/third-party-plugins.md)
- [Privacy and offline use](docs/privacy.md)
- [Code signing policy](docs/code-signing.md)
- [AI disclosure](docs/ai-disclosure.md)
- [Contributing](CONTRIBUTING.md)
- [Roadmap](docs/roadmap.md)
- [Sponsorship](docs/sponsorship.md)

## Forks

Chilpa is MIT and forks are welcome. Please run your own online services instead of `api.chilpa.app` and `lyrics.chilpa.app`, which answer only official builds, and keep your tests and CI away from them: [FORKS.md](FORKS.md).

## License

MIT; see [LICENSE](LICENSE). Third-party notices are in `licenses/`, and the
distributed packages include the licenses of the bundled Qt and runtime
components. Plugins and optional model downloads keep their own notices.

## Acknowledgements

This software stands on other people's work. Thank you to:

| | |
|---|---|
| <sub>**Platform**</sub> | <sub>[Qt](https://www.qt.io), [cxx-qt](https://github.com/KDAB/cxx-qt), [Rust](https://www.rust-lang.org), [SQLite](https://www.sqlite.org) with [rusqlite](https://github.com/rusqlite/rusqlite), [Wasmtime](https://wasmtime.dev)</sub> |
| <sub>**Audio**</sub> | <sub>[Symphonia](https://github.com/pdeljanov/Symphonia), [lofty](https://github.com/Serial-ATA/lofty-rs), [ebur128](https://github.com/sdroege/ebur128), [souvlaki](https://github.com/Sinono3/souvlaki), [dsd2pcm](https://sourceforge.net/projects/dsd2pcm/) by Sebastian Gesemann, [dst-decoder](https://crates.io/crates/dst-decoder) and the MPEG-4 DST reference authors</sub> |
| <sub>**Look and feel**</sub> | <sub>[Lucide](https://lucide.dev), [Tabler Icons](https://tabler.io/icons), [Inter](https://rsms.me/inter/) by Rasmus Andersson</sub> |
| <sub>**Metadata**</sub> | <sub>[MusicBrainz](https://musicbrainz.org), [Cover Art Archive](https://coverartarchive.org), [ListenBrainz](https://listenbrainz.org), [Last.fm](https://www.last.fm), [Discogs](https://www.discogs.com), [fanart.tv](https://fanart.tv)</sub> |
| <sub>**Lyrics**</sub> | <sub>[LRCLIB](https://lrclib.net), NetEase Cloud Music, Kugou, QQ Music, [Apple Music-like Lyrics](https://github.com/Steve-xmh/applemusic-like-lyrics)</sub> |
| <sub>**Servers**</sub> | <sub>[Jellyfin](https://jellyfin.org), [Navidrome](https://www.navidrome.org), [Plex](https://www.plex.tv), [Subsonic](http://www.subsonic.org), [Lyrion](https://lyrion.org)</sub> |
| <sub>**QBZ**</sub> | <sub>[QBZ](https://github.com/vicrodh/qbz), for everything it taught me, and above all its community: your feedback, your bug reports and your patience shaped most of what Chilpa is</sub> |
| <sub>**Crates**</sub> | <sub>The authors of every crate in `Cargo.lock`, whose work runs under all of the above</sub> |
