# Flatpak build notes

What a Flatpak build of Chilpa has to do by hand because `scripts/qt-run.sh`
and the Linux release packaging do it outside a manifest. This is not a
manifest. It lists build steps, environment, install paths and blockers, each
with the file it comes from.

Marks:

- **[read]**: taken from the cited file and line in this repository.
- **[unverified]**: inferred, or depends on the runtime or on flatpak-builder;
  it needs a real Flatpak build to confirm.
- **[built]**: seen in the first build of
  `packaging/flatpak/app.chilpa.Chilpa.yml` and in its installed result,
  2026-11-08: org.kde.Sdk 6.11 (Qt 6.11.3, base 25.08), rust-stable 25.08
  (Rust 1.98.1), io.qt.qtwebengine.BaseApp 6.11, flatpak-builder 1.4.12,
  Flatpak 1.18.4.

The target is `org.kde.Platform` / `org.kde.Sdk` 6.11 with sources generated
by flatpak-cargo-generator and an offline build. That build is
`packaging/flatpak/app.chilpa.Chilpa.yml`, run by `scripts/package-flatpak.sh`.

## 1. Cargo builds

Four packages are built, each with its own `-p`. No helper is
a dependency of `chilpa-qt`, so building `chilpa-qt` alone leaves them out.

| Package | Command used today | Source |
| --- | --- | --- |
| `chilpa-qt` | `cargo build -p chilpa-qt --release` | [read] `scripts/qt-run.sh:87` |
| `chilpa-qt` (release CI) | `cargo build --locked --release -p chilpa-qt` | [read] `.github/workflows/release-linux.yml:142` |
| `chilpa-web-sign-in` | `cargo build -p chilpa-web-sign-in --features webengine --release`, only when `pkg-config --atleast-version=6.9 Qt6WebEngineWidgets` succeeds | [read] `scripts/qt-run.sh:97-99` |
| `chilpa-cover-film` | `cargo build -p chilpa-cover-film --features video --release`, only on Linux when `pkg-config --exists libva libva-drm` succeeds; release CI always builds it | [read] `scripts/qt-run.sh`, `.github/workflows/release-linux.yml` |
| `chilpa-plugin-runner` | not built by `qt-run.sh` nor by the release workflow; binary name `chilpa-plugin-runner` | [read] `crates/chilpa-plugin-runner/Cargo.toml:9-11` |

- `chilpa-cover-film` runs bindgen over `vendor/libva-headers`, which needs
  libclang. The SDK and its Rust extension have none: the manifest adds
  `org.freedesktop.Sdk.Extension.llvm21` and sets `LIBCLANG_PATH` for that
  command alone, with the extension's `clang` in its `PATH`: bindgen asks it
  where `stddef.h` is ([read] `app.chilpa.Chilpa.yml`).
- Toolchain: Rust 1.96.0 in CI ([read] `release-linux.yml:113-115`),
  `rust-version = "1.96"`, edition 2021 ([read] `Cargo.toml:67-69`). There is
  no `rust-toolchain` file and no `[profile.*]` section.
- Release CI sets
  `RUSTFLAGS="--remap-path-prefix=$GITHUB_WORKSPACE=. --remap-path-prefix=$HOME/.cargo=/cargo"`
  ([read] `release-linux.yml:141`). `qt-run.sh` sets no `RUSTFLAGS`.
- `qt-run.sh` maps `JOBS` to `CARGO_BUILD_JOBS` ([read] `:73-76`); release CI
  uses `CARGO_BUILD_JOBS=2` ([read] `release-linux.yml:68`).
- Steps of `qt-run.sh` that a Flatpak build does not need: the `tools/lint/fast`
  run ([read] `:68-71`), the guard against another cargo process
  ([read] `:60-66`), `cargo metadata` piped to python3 ([read] `:78-81`), and
  the artifact directory with its git commit and dirty state
  ([read] `:107-145`). One step inside that block is needed: when
  `target/compat-runtime` exists, `scripts/package-compat.sh` copies it beside
  the binary as `compat-runtime` ([read] `:130-133`), which is where the
  compatibility worker looks for it (section 5).

## 2. Environment variables read at build time

| Variable | Read by | Effect |
| --- | --- | --- |
| `QMAKE` | [read] `crates/chilpa-qt-graphics/build.rs:30,47`; the vendored `qt-build-utils` ([read] `crates/chilpa-qt-kit/vendor/qt-build-utils/src/lib.rs:302-322`) | Path to `qmake`. Without it, `qmake6` and then `qmake` are looked up on `PATH` (`qt-build-utils` also tries `qmake-qt5` between them, [read] `:325-361`). If set to a wrong path, `qt-build-utils` fails and does not fall back. |
| `PKG_CONFIG_PATH` | [read] `crates/chilpa-web-sign-in/build.rs:13` | Where `Qt6WebEngineWidgets.pc` is found. |
| `SOURCE_DATE_EPOCH` | [read] `crates/chilpa-qt-about/build.rs:50-55` | Date of the About window's Build row; the clock when unset. |
| `CHILPA_BUILD_COMMIT` | [read] `crates/chilpa-qt-about/build.rs:51,56-62`, `build/stamp.rs:13,28` | Commit of the Build row, used when `git` is missing or its work tree is not this workspace (a source tree without `.git`). A full hex commit is cut to 9 digits; letters, digits and `.-_+` only, at most 64 characters. Git still wins when the tree is a git checkout. |
| `CXX_QT_QT_MODULES` | [read] `cxx-qt-build-0.7.3/src/lib.rs:302-303` (registry) | Not set by the repository. |

flatpak-builder sets `SOURCE_DATE_EPOCH` to the manifest's modification time
unless `--override-source-date-epoch` gives one ([built], its `--help`);
`scripts/package-flatpak.sh` passes the commit's time, and the About window
of the build read `2026-11-08 (9b186e0cb)` ([built]).

## 3. Qt

- Qt is found through `qmake -query` (`QT_INSTALL_HEADERS`, `QT_VERSION`,
  `QT_HOST_LIBEXECS`, `QT_HOST_BINS`, `QT_INSTALL_LIBEXECS`, `QT_INSTALL_BINS`)
  ([read] `qt-build-utils/src/lib.rs:307-310,618-633`). moc, rcc,
  qmltyperegistrar and qmlcachegen come from those paths.
- The vendored `qt-build-utils` is upstream 0.7.3 with one change: moc gets
  `--include qqmlregistration.h` when the module list contains `Qml`
  ([read] `qt-build-utils/src/lib.rs:678-682`, `ORIGIN.json`). It is applied
  through `[patch.crates-io]` with a path ([read] `Cargo.toml:130-131`).
- Qt modules linked: Core, Gui, Network, Qml, Quick, QuickControls2
  ([read] `crates/chilpa-qt/build.rs:43-47`, `crates/chilpa-qt-artwork/build.rs:35-38`,
  and `cxx-qt-lib` with `qt_full`). QtTest only in a test
  (`crates/chilpa-qt-devices/tests/storage_events.cpp`).
- QML imports used at runtime: QtQuick, QtQuick.Controls.Basic,
  QtQuick.Effects, QtQuick.Window, QtQuick.Dialogs, QtQuick.Controls.impl,
  QtQml, QtQml.Models, Qt.labs.qmlmodels ([read] `crates/*/qml`). SVG images are drawn from QML,
  so the QtSvg image format plugin is needed (the AUR package depends on
  `qt6-svg`, [read] `packaging/aur/chilpa-bin/PKGBUILD:22`); the runtime has
  `lib/plugins/imageformats/libqsvg.so` ([built]).
- `crates/chilpa-qt-graphics/build.rs`:
  - `build_scene_items()` requires Qt and fails the build without it:
    `QtBuild::new(...).expect("Qt6 is required for the scene items")`
    ([read] `:99-100`). It runs moc on six headers and includes
    `<rhi/qrhi.h>` ([read] `:106-113`; `cxx/linebed_item.cpp:25`). In
    org.kde.Sdk 6.11 that header is only at
    `include/QtGui/6.11.3/QtGui/rhi/qrhi.h`, the private folder below, so the
    build depends on that folder being added ([built]).
  - Private headers: `<headers>/{QtCore,QtGui,QtQml,QtQuick}/<version>` and
    `.../<version>/<Module>` are added only when the folder exists
    ([read] `:46-62`, `:118-134`). The only private header used is
    `private/qvulkandefaultinstance_p.h`, together with `vulkan/vulkan.h`,
    behind `__has_include` ([read] `cxx/probe.cpp:18-21`). Without them the
    build succeeds and the Vulkan device list is empty, leaving the renderer
    on Auto ([read] `build.rs:42-45`). org.kde.Sdk 6.11 ships both,
    `include/QtGui/6.11.3/QtGui/private` and `include/vulkan/vulkan.h`
    ([built]).
- `chilpa-web-sign-in` with `--features webengine` probes pkg-config
  `Qt6WebEngineWidgets` at 6.9 or later and panics without it
  ([read] `crates/chilpa-web-sign-in/build.rs:18-22`). Qt WebEngine is not part
  of org.kde.Platform; it comes from the `io.qt.qtwebengine.BaseApp` 6.11
  base app, whose `Qt6WebEngineWidgets.pc` sits in
  `/app/lib/x86_64-linux-gnu/pkgconfig`, outside the SDK's default
  `PKG_CONFIG_PATH`, and whose `QtWebEngineProcess` is in `/app/bin`
  ([built]). At runtime the window
  needs `QtWebEngineProcess` from `QTWEBENGINEPROCESS_PATH`, Qt's
  LibraryExecutables or Binaries path, or the executable's folder
  ([read] `cxx/window.cpp:138-152`).

## 4. Other build-time libraries (pkg-config)

| Module | Required by | When missing |
| --- | --- | --- |
| `libpipewire-0.3` >= 1.0 | [read] `crates/chilpa-pipewire/build.rs:5-9,33-36`; in the Flatpak, 1.6.11 from `modules/pipewire.yml` (section 11) | build fails |
| `alsa` | `alsa-sys` 0.6.1 `build.rs:7-14` (registry) | build fails |
| `dbus-1` >= 1.6 | `libdbus-sys` 0.2.7 `build.rs:15-26` (registry), through `crates/chilpa-alsa/Cargo.toml:13-14` | build fails |
| `jack` | `jack-sys` 0.5.1 `build.rs:11-14` (registry): `pkg_config::find_library("jack")` is unwrapped on Linux | build fails, although libjack is opened with dlopen at runtime |
| `libpulse`, `libpulse-simple` | `libpulse-sys` 1.23.0 `build.rs` (registry), through `crates/chilpa-pulse/Cargo.toml:15-16` | falls back to plain `-l` flags |
| `sqlite3` >= 3.34.1 | `libsqlite3-sys` 0.38.2 `build.rs:490-507` (registry); no crate enables `bundled` | falls back to `-lsqlite3` |
| OpenSSL | `openssl-sys` through native-tls ([read] `crates/chilpa-cast/Cargo.toml:15,26-27`) | `openssl.pc` 3.5.9 is in the SDK and links ([built]) |

`openssl-src` is in `Cargo.lock` ([read] `Cargo.lock:3367`) only for the
Android target's `vendored` feature ([read] `crates/chilpa-cast/Cargo.toml:20-21`).
It is not built on Linux (downloaded, never compiled, [built]), but
flatpak-cargo-generator lists it because it is in the lock file.

org.kde.Sdk 6.11 ships `jack.pc` (3.1409.0, PipeWire's JACK) and the
runtime ships `libjack.so.0` ([built]); `libpipewire-0.3` 1.4.9, `alsa`
1.2.14, `dbus-1` 1.16.2 and `sqlite3` 3.50.4 are there too. The build does not
use that PipeWire: `modules/pipewire.yml` installs 1.6.11 in `/app` first, and
the `chilpa` module stops unless `pkg-config --modversion libpipewire-0.3`
says 1.6.11 (section 11).

## 5. Install layout

Paths under `/app` follow the Flatpak convention. Sources are
repository-relative.

| Source | Install to | Notes |
| --- | --- | --- |
| `target/release/chilpa-qt` | `/app/bin/chilpa-qt` | |
| `target/release/chilpa-web-sign-in` | `/app/bin/chilpa-web-sign-in` | Found beside `chilpa-qt` with `current_exe().with_file_name(...)` and used only if it is a file ([read] `crates/chilpa-api/src/web_sign_in.rs:17,63-67`). Without it plugin sign-in links open in the browser ([read] `scripts/qt-run.sh:89-94`). |
| `target/release/chilpa-cover-film` | `/app/bin/chilpa-cover-film` | Found beside `chilpa-qt` and used only if it is a file ([read] `crates/chilpa-motion-covers/src/cover.rs`, `FilmCover::program`). Without it the setting of the immersive view's video covers is not offered. |
| `target/release/chilpa-plugin-runner` | `/app/libexec/chilpa-plugin-runner` | Hard-coded path ([read] `crates/chilpa-bwrap/src/flatpak.rs:23`). Inside a Flatpak the launcher selects the portal backend ([read] `crates/chilpa-bwrap/src/process.rs:64-73`), which starts every process plugin and the compatibility worker behind this runner. Without the file the backend answers "missing program" and no process plugin starts ([read] `flatpak.rs:109-111`). |
| `target/release/compat-runtime` (from `scripts/package-compat.sh`) | `/app/bin/compat-runtime` | The compatibility worker's `adapter/worker.pl` and `libraries/lib/perl5`, found beside the executable ([read] `crates/chilpa-bwrap/src/linux.rs:29-32`). `package-compat.sh` copies `compat/perl` as `adapter/` and the `libraries/` of the runtime folder it is given ([read] `scripts/package-compat.sh:4-15`). `scripts/build-compat-runtime.sh` builds that folder's modules; in the Flatpak, `modules/perl-modules.yml` stages them in `/app/lib/chilpa-compat` and the manifest copies them here ([built]). |
| Perl, built against the runtime's glibc | `/app/bin/perl` | Hard-coded path ([read] `crates/chilpa-bwrap/src/flatpak_worker.rs:21-22`); the runtime has no Perl. Without it, or without the adapter or its modules, the compatible plugins section says which is missing ([read] `flatpak_worker.rs:40-46`). |
| `packaging/linux/app.chilpa.Chilpa.desktop` | `/app/share/applications/app.chilpa.Chilpa.desktop` | Its `Exec=/usr/bin/chilpa-qt %U` ([read] `:8`) has to become `Exec=chilpa-qt %U`, as its comment says ([read] `:5-7`) and as the AppImage build rewrites it ([read] `scripts/package-linux.py:113`). `Icon=app.chilpa.Chilpa`, `StartupWMClass=chilpa-qt`. The window takes the desktop file name `app.chilpa.Chilpa` only when Qt finds that file in its applications folders ([read] `crates/chilpa-qt/src/main.rs:121-125`). |
| `packaging/linux/app.chilpa.Chilpa.svg` | `/app/share/icons/hicolor/scalable/apps/app.chilpa.Chilpa.svg` | The scalable application icon ([read] `packaging/linux/README.md`, "Desktop metadata"). The tarball and the AppImage install `assets/logo.png`, a 512x512 PNG, instead ([read] `scripts/package-linux.py:83-85,115`). |
| `packaging/linux/app.chilpa.Chilpa.metainfo.xml` | `/app/share/metainfo/app.chilpa.Chilpa.metainfo.xml` | Its `<launchable>` names `app.chilpa.Chilpa.desktop` ([read] `:40`). Checked with `appstreamcli validate --strict`, and the desktop entry with `desktop-file-validate` ([read] `packaging/linux/README.md`). |

Not installed in a Flatpak:

- `packaging/linux/chilpa-restart`, the AppImage updater and `release.json`:
  inside a sandbox the updates view takes the store's place and reads none of
  them; it checks and downloads nothing ([read]
  `crates/chilpa-api/src/appimage_updates.rs:24-40`). Outside one, the AppImage
  updater needs `$APPIMAGE` ([read] `:43`, `crates/chilpa-dirs/src/lib.rs:190-193`)
  and `release.json` turns on the tarball's self-update
  ([read] `crates/chilpa-api/src/bundle_updates.rs:57-66`).
- `packaging/linux/chilpa-mini-player-keep-above.kwinrule`: imported by hand,
  never installed by a package ([read] its lines 16-18).

Compiled into `chilpa-qt`, nothing to install:

- QML and its resources, as cxx-qt QML modules loaded from
  `qrc:/qt/qml/app/chilpa/...` ([read] `crates/chilpa-qt/build.rs:26-30,48-54`,
  `crates/chilpa-qt/src/main.rs:165`).
- Translations: the eight `.po` catalogs through `include_str!`
  ([read] `crates/chilpa-i18n/src/lib.rs:26-35`).
- Fonts `Inter.ttf` and `LINESeedJP-Regular.ttf` in the kit's resources
  ([read] `crates/chilpa-qt-kit/build.rs:32`, `crates/chilpa-qt/src/main.rs:69,72`).
- Icons and tray pixmaps ([read] `crates/chilpa-mpris/src/tray.rs:26-41`).
- The plugin index, through
  `include_bytes!("../../../packaging/plugins/index.json")`
  ([read] `crates/chilpa-plugin-catalogs/src/lib.rs:16`). The build
  therefore needs the whole repository, not only `crates/`.

## 6. License files

The AppImage installs these under `usr/share/licenses/chilpa/`
([read] `scripts/package-linux.py:152-163`); the tarball puts the first group
under `licenses/` ([read] `:84-91`). For the Flatpak the folder is
`/app/share/licenses/app.chilpa.Chilpa/`.

| Source | Installed name |
| --- | --- |
| `LICENSE` | `LICENSE` |
| `licenses/` (10 files: `Apache-2.0-dst-decoder.txt`, `dsd2pcm-BSD-2-Clause.txt`, `dst-decoder-NOTICE.md`, `dst-decoder-upstream-NOTICE.txt`, `genre-lists.txt`, `immersive-renderers-MIT.txt`, `inter-OFL.txt`, `lucide-icons.txt`, `source-icons.txt`, `tabler-icons.txt`) | same names |
| `vendor/chilpa-plugin-api/LICENSE` | `plugin-protocol-MIT.txt` |
| `packaging/linux/Inter-OFL.txt` | `Inter-OFL.txt` (byte-identical to `licenses/inter-OFL.txt`) |

AppImage only, because it bundles Qt and the updater: `Qt-LGPL-3.0.txt`,
`Qt-GPL-3.0.txt`, a generated `Qt-source.txt`, Qt's own `Licenses/` folder and
`AppImageUpdate.txt` ([read] `scripts/package-linux.py:156-163`). In a Flatpak
Qt comes from the runtime.

Files the packaging scripts do not install, found in the tree:

- `crates/chilpa-qt-sources/third-party/LICENSE-circle-flags.md`
- `crates/chilpa-qt-kit/vendor/qt-build-utils/LICENSE-APACHE` and `NOTICE`

There is no generated notices file for the Rust crates in the lock file: no
cargo-about configuration and no checked-in notices file. `tools/lint/licencias`
only reports from `cargo metadata`, and `deny.toml` configures cargo-deny.
No license text for the embedded LINE Seed JP font was found in the tree.

## 7. Offline build with vendored sources

- `Cargo.lock`: 512 crates.io registry entries, no `git+` source and no other
  registry. `qt-build-utils` and `chilpa-plugin-api` are path entries
  ([read] `Cargo.lock:737-740,3568-3574`).
- Workspace path crates outside `crates/`: `vendor/chilpa-plugin-api`
  (depends only on serde) and `crates/chilpa-qt-kit/vendor/qt-build-utils`,
  both excluded from the workspace and present in the tree
  ([read] `Cargo.toml:3,128,130-131`).
- No crate declares a `git =` dependency or a `path =` outside the repository.
- `.cargo/config.toml` only sets `[net] git-fetch-with-cli = true`
  ([read] `.cargo/config.toml:2-3`); with no git dependencies it has no
  effect. A vendored build adds its own source replacement next to it.
- No build script reaches the network. The only programs build scripts run
  are `git` ([read] `crates/chilpa-qt-about/build.rs:36-41`, optional), `qmake`
  ([read] `crates/chilpa-qt-graphics/build.rs:32`) and Qt's host tools through
  `qt-build-utils`.
- A `[patch.crates-io]` entry with a path works together with a source
  replacement to a vendored directory: `cargo build --offline --locked`
  built all three packages from flatpak-cargo-generator's sources, the
  release build of `chilpa-qt` and `chilpa-plugin-runner` in 61 min with
  two jobs ([built]).
- `cargo-sources.json` has to be generated from the `Cargo.lock` of the
  commit being built; `--locked` refuses a lock file that is out of date.

## 8. What the code expects from the sandbox at runtime

Every check for a Flatpak goes through `chilpa_dirs::sandbox()`, which
reads `/.flatpak-info` once ([read] `crates/chilpa-dirs/src/lib.rs:148-151`).
`chilpa-pipewire` keeps its own copy of that check behind the playback shield
([read] `crates/chilpa-pipewire/src/setup.rs:160-177`).

- Credentials: inside a Flatpak the box asks the desktop portal's
  `org.freedesktop.portal.Secret` for the app's value and never the Secret
  Service; without an answer within 30 s it falls back to a key derived from
  `/etc/machine-id` and an install id
  ([read] `crates/chilpa-secrets/src/backend.rs:96-106`, `src/portal.rs`).
  Which desktops serve that portal interface (gnome-keyring, KWallet) on the
  target systems: [unverified].
- Process plugins and the compatibility worker:
  `org.freedesktop.portal.Flatpak` `Spawn`, version 3 or later
  ([read] `crates/chilpa-bwrap/src/portal.rs:27-32`), with the runner and Perl
  of section 5.
- Other portals, all on the session bus: `Inhibit` keeps the machine awake
  while playing, where logind is used outside a sandbox
  ([read] `crates/chilpa-mpris/src/inhibit.rs:28,80`); `Settings` gives the
  colour scheme and accent ([read] `crates/chilpa-mpris/src/portal.rs:21`,
  `crates/chilpa-api/src/sandbox.rs:83-89`); `Documents` maps a folder chosen
  through the file chooser to its host path ([read] `portal.rs:23`);
  `Realtime` raises the thread that feeds an ALSA device when RealtimeKit on
  the system bus does not answer ([read] `crates/chilpa-alsa/src/realtime.rs:16-19,40`).
  No portal names the desktop's wallpaper, so the wallpaper background has
  none in a sandbox ([read] `crates/chilpa-api/src/wallpaper.rs:24`).
- Devices, sockets and bus names for direct audio. The manifest of Chilpa's
  own repository grants three, which the owner has still to confirm
  (2026-11-08): `--device=all` for the cards in `/dev/snd`, without which the
  direct stacks offer no card ([read] `crates/chilpa-alsa/src/backends.rs:70-75`),
  in place of `--device=dri`, which it includes; `--filesystem=xdg-run/pipewire-0:ro`
  for PipeWire's own socket, which its ALSA PCM, the native DSD stream and its
  JACK library connect to ([read] `crates/chilpa-pipewire/src/lib.rs:252-258`,
  `crates/chilpa-jack/src/lib.rs:285`); and
  `--own-name=org.freedesktop.ReserveDevice1.*`, the name a card held
  exclusively is reserved under (`crates/chilpa-alsa/src/reserve.rs`).
  flatpak-builder-lint flags none of the three ([built], 2026-11-08); it
  flags `all` beside `dri` as redundant. Flathub's reviewers refuse the
  reservation name, so a Flathub-style manifest leaves all three to the user:
  `flatpak override --user --device=all app.chilpa.Chilpa`,
  `--filesystem=xdg-run/pipewire-0` and
  `--own-name=org.freedesktop.ReserveDevice1.*`, which the code names when it
  misses one. Without the reservation name the bus refuses it, and the card
  is opened without a reservation, said once in the log ([read]
  `reserve.rs`, `denied`). PipeWire's exclusive mode also needs the host's
  `default.clock.allowed-rates` to cover the tracks' rates: WirePlumber gives
  a Flatpak client the graph's settings read-only, so `clock.force-rate`
  cannot be written from the sandbox ([read]
  `crates/chilpa-pipewire/src/lib.rs`, `held_at`). A rate outside that list
  fails the exclusive open, and nothing then opens the output shared
  ([read] `held_at` and `open` there, `crates/chilpa-core/src/queue_playback.rs`,
  `play_queue_told`): the track does not play. Reported 2026-11-08; not
  changed here, it is in the playback shield. An exclusive stream is also
  refused while another program is linked to the same sink: WirePlumber's
  `prepare-link.lua` answers -2, which ALSA reports as ENOENT from
  `snd_pcm_hw_params`, and Chilpa says another program is using the output.
  With those programs closed, an exclusive stream at a rate in the list
  opens although the `clock.force-rate` write is dropped (seen 2026-11-08;
  `prepare-link.lua` not read here). `pactl` talks to the PulseAudio
  socket instead, so the PipeWire stack also checks for PipeWire's own socket
  after `pactl` has answered ([read] `crates/chilpa-pipewire/src/lib.rs:398-400,440`).
- Discord Rich Presence reaches Discord's socket through two lines, the
  ones Fooyin's Flathub manifest uses: `--filesystem=xdg-run/discord-ipc-0`,
  where a Discord installed on the system listens, and
  `--filesystem=xdg-run/app/com.discordapp.Discord:create`, the Discord
  Flatpak's folder. Both show inside the sandbox where the presence looks
  for them, so no wrapper links them ([read]
  `crates/chilpa-discord/src/ipc.rs`, `pipe_folders`). Other Discord
  clients in a Flatpak of their own, and a Discord that listens on another
  number than 0, are not reached.
- Device sync finds memory cards under `/run/media` or `/media`
  ([read] `crates/chilpa-dirs/src/lib.rs:182-187`); when neither is visible
  it says so and offers a folder chosen on the card
  ([read] `crates/chilpa-api/src/sandbox.rs:182-197`).
- Programs run by name, all optional (a missing one is tolerated): `pactl`,
  `pw-metadata`, `pw-dump`, `aplay`, `systemctl --user`, `pgrep`,
  `gsettings`, `xfconf-query`, `adb` ([read] `crates/chilpa-pipewire/src/lib.rs:84,93-105`,
  `src/setup.rs:41-52`, `crates/chilpa-dirs/src/lib.rs:99`,
  `crates/chilpa-devices/src/transport/adb.rs:13`). The HiFi wizard reads
  WirePlumber's clients out of `pw-dump` and ALSA's own list of PCMs before it
  asks `systemctl`, `pgrep` or `aplay` ([read] `src/setup.rs:32-79`). In a
  sandbox the desktop's colours come from the `Settings` portal and not from
  `gsettings` ([read] `crates/chilpa-api/src/sandbox.rs:83-89`). The
  org.kde.Platform 6.11 runtime has `pactl`, `pw-metadata`, `pw-dump`,
  `pgrep` and `gsettings`; it has no `aplay`, `systemctl`, `xfconf-query`
  or `adb` ([built]).
- Linked system libraries: Qt, libpipewire-0.3 (in the Flatpak, the 1.6.11
  of section 11, not the runtime's), libasound, libpulse and
  libpulse-simple, libdbus-1, libsqlite3, OpenSSL. libjack is opened with
  dlopen as `libjack.so.0` ([read] `jack-sys` 0.5.1 `src/consts.rs:17`,
  registry). Decoding, CD reading and TLS for streams are pure Rust, and so
  is D-Bus for MPRIS and the Inhibit, Settings, Documents, Secret and Flatpak
  portals (zbus). RealtimeKit and the Realtime portal go through libdbus-1
  ([read] `crates/chilpa-alsa/src/realtime.rs:23-24`,
  `crates/chilpa-alsa/Cargo.toml:13`).

## 9. Blockers, in the order a build meets them

1. `jack-sys` needs `jack.pc` at build time on Linux (section 4). The SDK
   has it ([built]).
2. `libpipewire-0.3` >= 1.0, `alsa` and `dbus-1` >= 1.6 must be found by
   pkg-config (section 4).
3. `qmake` (or `qmake6`) must answer for the SDK's Qt, or `QMAKE` must point
   at it; a wrong `QMAKE` is fatal (section 2).
4. `chilpa-web-sign-in --features webengine` needs `Qt6WebEngineWidgets` 6.9
   or later on `PKG_CONFIG_PATH`; without Qt WebEngine, build the other two
   packages only.
5. Without `.git` in the build directory, set `CHILPA_BUILD_COMMIT`, or the
   About window names no commit; set `SOURCE_DATE_EPOCH` for a reproducible
   build date.
6. `chilpa-plugin-runner` is not built by `qt-run.sh` nor by the release
   workflow; the manifest builds it with `chilpa-qt` and installs it at
   `/app/libexec`. Inside a Flatpak every process plugin starts through the
   portal behind it, so without it none starts (section 5).
7. The compatibility worker needs Perl at `/app/bin/perl`, built for the
   runtime, and `compat-runtime` with its Perl modules beside `chilpa-qt`.
   `modules/perl.yml` and `modules/perl-modules.yml` build both (section 5).
   The adapter's 15 test files pass with that Perl and those modules
   ([built]).

## 10. Known limits of the sandbox boundary

What the code cannot close from inside the Flatpak, each with what bounds it
today. Read from the code at the cited lines; the portal's and bubblewrap's
behaviour from their sources (flatpak `portal/flatpak-portal.c`, bubblewrap
`bubblewrap.c`, main branches, read 2026-11-07; RealtimeKit's
`rtkit-daemon.c`, read 2026-11-08).

- **The portal forgets a process at its exit.** When the process it started
  exits, the portal emits `SpawnExited`, drops the pid and answers a later
  `SpawnSignal` with "No such pid" (`child_watch_died`,
  `handle_spawn_signal`). Its process is bubblewrap's outer one, which exits
  when the sandbox's first process exits while the sandbox's pid 1 keeps
  running with whatever that process left (`monitor_child`, `do_init`). So
  `chilpa-plugin-runner` does not exec the plugin: it runs it as a child,
  adopts its orphans as a child subreaper and ends them before exiting
  ([read] `crates/chilpa-plugin-runner/src/lib.rs`, `supervise` and
  `end_all`). Flatpak's seccomp filter allows `PR_SET_CHILD_SUBREAPER`,
  both in the application's sandbox and in a `Spawn` with `SANDBOX`,
  `CLEAR_ENV`, `WATCH_BUS` and `NO_NETWORK`: the call returns 0, reads back
  1 and an orphan is reparented to the caller ([built]). The runner started
  there exits with its program's status, and an orphan in a session of its
  own is gone when it exits. A plugin's child and orphan were gone within
  1 s of `chilpa-qt` being killed with SIGKILL or SIGTERM, and no instance
  of the application was left ([built]). Before the plugin starts, the
  runner closes its own descriptors, wipes its environment and becomes
  undumpable, so the plugin, which runs as the same user, reads neither
  through `/proc/$PPID` ([read] `lib.rs`, `conceal`).
- **What the sandbox's pid 1 holds.** `flatpak run` turns its
  environment, less the variables Flatpak always drops, into `--setenv`
  arguments for bubblewrap, and bubblewrap's pid 1 in the sandbox keeps
  them in memory, dumpable and under the plugin's own user (flatpak 1.16.6
  and 1.18.4 `common/flatpak-run.c`, `flatpak_bwrap_envp_to_args`;
  bubblewrap `drop_privs`; read 2026-12-21). Where Yama is absent or
  `ptrace_scope` is 0, a plugin can read them from `/proc/1/mem`; the
  runner's concealment does not cover it. The spawn flag `CLEAR_ENV`
  empties that environment only before interface version 7. Flatpak
  1.15.11 to 1.16.6 speak version 7 and start nothing when asked (#108),
  so version 7 is not asked, and version 8 starts `flatpak run` with an
  environment whatever it is asked. So from version 5 every spawn names
  Chilpa's own variables in `unset-env`, which removes them before the
  arguments are built ([read] `crates/chilpa-bwrap/src/portal.rs`,
  `unset_names`). Not closed: a variable of the environment Chilpa was
  launched with that Chilpa's process does not have (started with
  `flatpak run --unset-env=NAME`, the instance's saved environment still
  has NAME); a name outside ASCII; and the names sent, not their values,
  which `flatpak run` writes into the sandbox's `/.flatpak-info`. The
  development releases 1.15.6 to 1.15.10 speak version 6 and fail as 1.16
  does. The version is read once, when Chilpa connects: after Flatpak
  changes from 1.14 to 1.16 under a running Chilpa, plugins do not start
  until Chilpa restarts. All of this was derived from the sources, not
  run against a real pid 1 or a Flatpak 1.16 host.
- **A plugin that kills its runner.** The plugin runs as the runner's own
  user and can `kill(getppid(), SIGKILL)`; nothing in the sandbox can
  forbid it. The plugin itself dies with the runner (`PR_SET_PDEATHSIG`,
  [read] `lib.rs`, `die_with`), but what the plugin started on its own has
  no such tie: it is left under the sandbox's pid 1, and the portal, which
  saw its process exit, no longer answers for it. What it keeps, it keeps:
  the network, when the plugin was given it, and descriptor 3, when the
  plugin was handed a Documents folder through it. Landlock and the seccomp
  filter stay with it (both are inherited and cannot be dropped), so that
  descriptor still reaches the folder and nothing beside it. It ends when
  Chilpa leaves the bus only if it does not ignore SIGINT. Closing this needs the
  sandbox's pid 1 to end what it holds when the runner goes, which
  bubblewrap does only with `--die-with-parent`, an option the portal does
  not pass.
- **Chilpa leaving the bus sends SIGINT, not SIGKILL.** `WATCH_BUS` ends
  each sandbox with `killpg(pid, SIGINT)` (`name_owner_changed`). The runner
  hands SIGINT, SIGTERM and SIGHUP on to the plugin, gives it 2 s to exit
  and then kills everything below it; a plugin that ignores SIGINT is still
  ended that way ([read] `lib.rs`, `supervise`).
- **End of output while the plugin lives: a test for a real Flatpak.** The
  runner lets go of its copies of the plugin's standard input and output
  ([read] `lib.rs`, `release_stdio`), so a plugin that closes its standard
  output gives Chilpa end of file outside a sandbox. Under the portal,
  bubblewrap's monitor and the sandbox's pid 1 may hold copies too:
  [unverified]. To check inside the Chilpa Flatpak: a process plugin that
  answers `initialize`, then closes its standard output and sleeps; the
  plugin's channel should report it closed within a second, not when the
  sleep ends.
- **A portal that restarts while the bus stays.** The reader of exits and
  answers keeps the connection that owns the portal's name current from the
  bus's `NameOwnerChanged`, so the next `Spawn` is answered and its exit read
  from the new instance; a call the old instance left unanswered gets the
  bus's own error and fails at once ([read]
  `crates/chilpa-bwrap/src/portal.rs`, `read`). What the old instance
  started can no longer be signalled: `SpawnSignal` goes to the name, which
  the new instance holds, and it does not know those pids. Those sandboxes
  end when their plugin exits on its closed pipes, or with Chilpa leaving
  the bus only if the old instance's watch survived it, which nothing here
  checks.
- **A spawn the portal never answers.** A `Spawn` answered after its caller
  gave up (10 s, [read] `crates/chilpa-bwrap/src/portal.rs:77-79`) is ended
  when the answer comes, also when the ledger no longer keeps that call or
  has no room left to track the process; one never answered runs until
  Chilpa leaves the bus. A signal the portal refuses is sent again while the process is
  waited for, and a process whose handle goes while it may still run stays
  in the ledger and is signalled from a thread of its own ([read]
  `portal.rs`, `wait`, `Drop for PortalProcess`, `end_abandoned`).
- **The compatibility worker's root, /dev and /tmp: writable, private, and
  bounded only by the runner's limits.** In a sandboxed spawn /tmp is not a
  mount of its own: it is part of the sandbox's root, a tmpfs bubblewrap
  makes for that spawn, sized at half the machine's memory, and `/dev` is
  another; both are writable, and both are discarded when the sandbox ends
  ([built]). Bubblewrap outside Flatpak remounts its root and `/dev`
  read-only and mounts a 16 MiB tmpfs at /tmp ([read]
  `crates/chilpa-bwrap/src/linux_bwrap.rs`, `launch`); the portal has no
  option for either. That is not an escape: what the worker writes there is
  seen by nothing else, neither the host, nor Chilpa, nor the next worker,
  while `/usr`, `/app` and its package stay read-only and the package cannot
  be moved. The worker conformance checks exactly that for each backend
  ([read] `crates/chilpa-bwrap/src/worker_conformance.rs`, `Root`): read-only
  root and `/dev` under bubblewrap; under the portal, writable, with a
  second worker started beside the first not seeing what the first wrote
  and the application not seeing it either; both checks pass, the second
  through the portal inside a Flatpak of this tree ([built],
  `flatpak_worker::tests::an_isolated_worker_cannot_fork_or_use_network_and_timeout_revokes_it_through_the_portal`).
  What remains is memory: a
  tmpfs counts against RAM, and what bounds the worker's writes is what
  the runner sets ([read] `crates/chilpa-bwrap/src/flatpak_worker.rs`,
  `launch`): no forks (`--nproc=0`), 1 MiB per file (`--fsize`), 64
  descriptors and 120 s of CPU in all. They bound each file and the time
  spent writing, not the sum of the files: a worker that writes and closes
  files in a loop can take up to that half of the memory until it exits or
  its CPU runs out. Nothing cheaper bounds it from inside: the address-space
  limit does not count a tmpfs file's pages, which are not mapped by the
  writer; the sandbox cannot mount a bounded tmpfs, since Flatpak's seccomp
  filter answers `mount` and `unshare` with EPERM (flatpak 1.18.4
  `common/flatpak-run.c`, `setup_seccomp`); and Landlock, which could make
  the root read-only but not bound /tmp, is not in every kernel (not in the
  one these notes were built on). Lowering the limits does not change the
  order of magnitude, since writing a tmpfs takes little CPU per byte, and
  it would cut the worker's legitimate work first; they stay as
  bubblewrap's.
- **A folder from the file chooser reaches a plugin as a descriptor.**
  Without a filesystem permission, the file chooser hands the application
  a folder of the Documents portal, `$XDG_RUNTIME_DIR/doc/<id>/<name>`,
  which the application's descriptors name as `/run/flatpak/doc/<id>/<name>`
  ([built]). The portal cannot mount that in another sandbox: it checks
  each `sandbox-expose-fd` by statting the path the descriptor names on the
  host, where the Documents portal shows the same document as another
  inode, logs the mismatch at info level and starts the process without it
  (flatpak 1.18.4 `portal/flatpak-portal.c`, `validate_opath_fd`,
  `handle_spawn`); and a
  sandboxed spawn gets no Documents portal of its own
  (`common/flatpak-run.c`, `flatpak_run_app`). A descriptor reaches the
  Documents portal from any sandbox, and a write through it lands in the
  chosen host folder, from the plugin and from the children that inherit it
  ([built], a throwaway application spawning `bash` through the portal).
  So a Documents folder is not given to `sandbox-expose-fd`; it is handed
  over at descriptor 3 and the plugin is told `/proc/self/fd/3` as its
  `export_dir`. Any other export folder is mounted at its own path, as
  before, and held at descriptor 3 for the runner alone. The runner gets
  `--export=PATH` and checks, before the plugin exists, that PATH is the
  folder descriptor 3 holds and can be written ([read]
  `crates/chilpa-plugin-runner/src/lib.rs`, `check_export`). A folder
  Chilpa cannot write is refused before the spawn, since the portal would
  skip it too.
- **A path resolved from descriptor 3 walks Chilpa's sandbox, not the
  plugin's.** The descriptor was opened in Chilpa's mount namespace, and
  `..` from it climbs that tree: through `/proc/self/fd/3/..` a process in a
  sandbox of its own listed, read and wrote the folder's siblings and
  climbed above them ([built], bubblewrap with an `O_PATH` descriptor,
  2026-11-08). In Chilpa's sandbox that reaches Chilpa's data and settings,
  every folder the Documents portal granted Chilpa, and the sockets of its
  session bus (and through it the portal's unsandboxed `Spawn`), display and
  sound server. No mount inside a Flatpak can cut that tree (`mount`,
  `unshare` and `open_tree` are refused), so:
  - A folder the portal mounts reaches the plugin only at its path: the
    runner closes descriptor 3 after its check ([read] `main.rs`,
    `through_descriptor`).
  - A Documents folder, which only the descriptor reaches, is kept for the
    plugin, and the runner confines the plugin between fork and exec
    ([read] `crates/chilpa-plugin-runner/src/confine.rs`): Landlock 3 or
    later handles every file right it knows and grants them only beneath
    the plugin's own root and beneath the folder, so a file reached through
    `..` is refused whatever the mount; and a seccomp filter answers EACCES
    to `socket(AF_UNIX, ...)`, to a datagram `socketpair(AF_UNIX, ...)` and
    to `inotify_add_watch`, and ENOSYS to `io_uring_setup`,
    `io_uring_enter`, `io_uring_register` and a call through another ABI.
    Version 3 is the first that covers `truncate` by path; pathname sockets
    are covered by Landlock only from version 9, hence the filter. io_uring
    goes whole because its socket operation creates a socket the filter
    never sees; a datagram pair goes because its endpoint can `sendto` any
    socket by its path ([built], 2026-11-08). Stream and seqpacket pairs
    stay: a stream endpoint refuses an address (EISCONN) and a seqpacket
    one sends to its peer whatever address it is given ([built]). Neither
    `sendto` nor `sendmsg` can be filtered on their address, which is
    behind a pointer; with no socket able to use one, none needs to be.
  - Without Landlock 3 such a folder is never handed over: choosing it says
    why, a recorded one is dropped before the launch and the plugin starts
    without `export_dir`, its page saying why, the backend refuses one it
    is given, and the runner refuses to start the plugin ([read]
    `crates/chilpa-api/src/plugin_export.rs`, `unconfinable_message`,
    `refusal`). The message gives the way that needs no Landlock:
    `flatpak override --user --filesystem=/path/to/folder app.chilpa.Chilpa`,
    a restart, and choosing the folder again. With that access the file
    chooser hands back the folder's own path instead of a Documents one
    (xdg-desktop-portal registers a document only for a file the
    application cannot reach), so it is a mounted folder like any other:
    the portal mounts it into the plugin's sandbox at that path and the
    runner closes descriptor 3 ([built], the mounted case of the portal
    smoke, 2026-11-08). The file chooser's side was not run here. The kernel needs
    `CONFIG_SECURITY_LANDLOCK=y` and `landlock` in `CONFIG_LSM` or `lsm=`.
    The kernel these notes were built on (7.3.1-gentoo) has no Landlock:
    there the refusal is what was run ([built],
    `tests/export.rs`, `a_plugin_given_the_export_folder_s_descriptor_cannot_walk_out_of_it`),
    and the confined start has not run on any kernel yet [unverified].
  - What the confinement leaves: a path outside the folder that the plugin
    guesses can still be looked up, its metadata read, and its mode, times
    and extended attributes changed (Landlock does not cover them); opening
    it, listing, writing, creating, removing, renaming, truncating and
    running it are refused. A folder granted with `flatpak override
    --filesystem=PATH` is mounted at its path and needs none of this.
- **The ready line comes after the exec.** The runner writes it on
  descriptor 4, a pipe of its own that the plugin never holds, once
  `Command::spawn` returns, which is after the exec succeeded; a refusal or
  a program that cannot be executed closes it with nothing written, and the
  launch fails there ([read] `main.rs`; `crates/chilpa-bwrap/src/flatpak.rs`,
  `ready`). Inside a Flatpak of this tree (2026-11-08, before these
  changes), a plugin wrote into a Documents folder through
  `/proc/self/fd/3`; a read-only Documents folder was refused before the
  spawn; and a folder of the application's own `/tmp`, which the portal
  skips, failed the launch with the runner's "it is not there" ([built],
  `flatpak::tests::a_documents_folder_takes_the_plugin_s_writes_until_it_is_revoked_through_the_portal`).
  The real runner, given a Documents folder granted from the host outside
  the application's sandbox, let the plugin write there, and refused with
  126 once the grant was revoked ([built]). The Documents portal answers
  `access(W_OK)` with the grant, not only the host folder's mode
  (xdg-desktop-portal 1.20.4 `document-portal/document-portal-fuse.c`,
  `xdp_fuse_access`). Revoking the grant while the plugin runs makes its
  next write fail with EACCES ([built]); revoked before a start, the folder
  no longer resolves: the launch is refused when it is asked to hand it
  over ([built]), and Chilpa, which resolves the recorded folder first,
  shows no export folder for the plugin and starts it without `export_dir`
  ([read] `crates/chilpa-api/src/plugin_export.rs`, `read_with`). A
  `/proc/self/fd/3` path is valid in the plugin and in what inherits the
  descriptor; resolving it with `realpath` fails, since it names a path that
  does not exist in the plugin's sandbox ([built]).
- **Locks held across portal calls.** `Natives::lifecycle` is held while a
  plugin is stopped and started ([read] `crates/chilpa-api/src/natives.rs:77-78`,
  `:265-266`, `:276-277`), and enabling, disabling, updating and granting
  network hold `Mutex<Plugins>` around `reload_one`, which stops and starts
  ([read] `crates/chilpa-api/src/plugin_center.rs:393-398`,
  `crates/chilpa-api/src/plugin_updates.rs:35`,
  `crates/chilpa-api/src/plugins.rs:352-354`). Each wait has a bound: 3 s
  for a `SpawnSignal` answer and 10 s for the exit, then 2 s for a worker's
  pipe threads ([read] `crates/chilpa-plugin/src/pipe_transport.rs:16`);
  10 s for a `Spawn` answer and 15 s for the plugin's greeting
  ([read] `natives.rs:24`). A slow portal therefore holds plugin management
  for up to about 40 s per plugin, and a network change replaces the
  plugins one after another under the lifecycle lock. Moving the portal
  calls out of these locks would let stops, starts, updates and restarts
  of the same plugin interleave, which the restart's generation check
  relies on not happening; it is not a small change and is not made here.
- **Real time through the portal lowers the hard time limit for good.**
  RealtimeKit reads the hard `RLIMIT_RTTIME` of the process it is asked for
  and refuses above its `RTTimeUSecMax` (200 ms by default), before it
  grants and again after (`verify_process_rttime`); the soft limit alone
  does not do. So a hard limit above that is lowered to it before the
  portal is asked, and one already lower is left as it is ([read]
  `crates/chilpa-alsa/src/realtime.rs`, `granted_by_portal`, `rt_time_for`).
  If the portal then refuses, the hard limit cannot go back up without
  CAP_SYS_RESOURCE; the soft one comes back within it. What stays lowered
  bounds only real-time threads, and inside a Flatpak every real-time grant
  comes from RealtimeKit, which requires the same limit; ordinary threads
  are not bounded by it.

## 11. PipeWire 1.6 in /app, for native DSD

Native DSD through PipeWire needs reliable transport, which PipeWire has
from 1.6 on and which runs on both sides: the node and port scheduling and
`pw_stream`'s buffer handoff are in libpipewire (`src/pipewire/impl-node.c`,
`impl-port.c`, `stream.c:2550-2551` of 1.6.11), which a client loads. So
Chilpa asks the server's version (core info) and `pw_get_library_version()`
for 1.6 or later before it offers native DSD, and converts DSD to PCM
otherwise ([read] `crates/chilpa-pipewire/native/dsd_session.c:228-236`,
`native/dsd_format.c:8`). The check is at run time only; nothing in the
native code depends on the headers' version ([read] `native/*.c`).
org.kde.Platform 6.11 ships libpipewire 1.4.9
(`lib/x86_64-linux-gnu/libpipewire-0.3.so.0.1409.0`, [read]), so inside the
Flatpak native DSD was never offered, whatever the host's server was:
`pipewire-dsd.unavailable reason=PipeWire before 1.6, in the server or in
this library` in the log, with the host at 1.6.11.

`modules/pipewire.yml` builds PipeWire 1.6.11, the host's release, from
GitLab's archive of the tag (its sha256 in the module; SHA512 and size equal
to Gentoo's Manifest for the same release, [read]). What it keeps:

- `libpipewire-0.3.so.0.1611.0`, with the runtime library's soname
  `libpipewire-0.3.so.0`, in `/app/lib`. A Flatpak's loader searches
  `/app/lib` before the runtime, so `chilpa-qt` and every runtime library
  that needs `libpipewire-0.3.so.0` load this one. Inside the sandbox `ldd`
  resolves it to `/app/lib` for `chilpa-qt`, both ALSA PipeWire plugins and
  `libjack.so.0`; a running `chilpa-qt` maps
  `/app/lib/libpipewire-0.3.so.0.1611.0`; and the runtime's `pw-cli` says
  "Linked with libpipewire 1.6.11" and reaches the host's server as
  version 1.6.11 ([built], a build of this manifest under a throwaway id,
  2026-11-08).
- The modules `client.conf` and `jack.conf` load (`rt`, `protocol-native`,
  `client-node`, `client-device`, `adapter`, `metadata`,
  `session-manager`), in `/app/lib/pipewire-0.3`; `client.conf` names them
  without `ifexists`, so a missing one fails the context.
- The SPA plugins a client loads, `support` (with `dbus`) and
  `audioconvert`, which `pw_stream`'s adapter uses for every audio stream
  ([read] `stream.c:2197-2212`), in `/app/lib/spa-0.2`, beside `libspa.so`.
- `client.conf`, `client.conf.avail` and `jack.conf` in
  `/app/share/pipewire`.

Built with `prefix=/app`, the library looks for its modules, SPA plugins
and configuration only under `/app` (`MODULEDIR`, `PLUGINDIR`,
`PIPEWIRE_CONFDATADIR` in 1.6.11's `meson.build:244-256`), never in the
runtime's 1.4.9 folders, and the runtime sets none of `SPA_PLUGIN_DIR`,
`PIPEWIRE_MODULE_DIR` or `PIPEWIRE_CONFIG_DIR` ([read], its `metadata`). What
it links besides libc and libm is `libdbus-1.so.3` (`module-rt`,
`libspa-dbus`), which the runtime has ([read], `readelf -d` of a staged
install). The daemon, the tools, the server's modules, its configuration
and the `aec` and `filter-graph` plugins are removed; the runtime's own
`pw-dump`, `pw-metadata` and `pactl`, which Chilpa runs by name, stay and
load this library.

The meson options are `auto_features=disabled` plus the few the client
needs; everything else that defaults to enabled is turned off by name, and
`session-managers=[]` keeps meson from fetching WirePlumber. A staged
install with these options in org.kde.Sdk 6.11 took 2 min 46 s with two
jobs and came to 11 MiB before cleanup ([read], 2026-11-08). In the built
application `/app` holds the library, the seven modules, `libspa.so`,
`support` with `dbus`, `audioconvert`, `client.conf`, `client.conf.avail`
and `jack.conf`, and no PipeWire binary, header or pkg-config file; the
whole build took 87 min with two jobs, and flatpak-builder-lint reports
only the two screenshot rules of `lint-exceptions.json` on the build
directory and the repository ([built]).

The runtime's own PipeWire plugins keep running against this library: the
ALSA PCM plugin (`alsa-lib/libasound_module_pcm_pipewire.so`, the
`pipewire:` PCM of section 8), the ALSA control plugin and PipeWire's JACK
library (`libjack.so.0`) were built against 1.4.9, and import 42, 34 and 64
`pw_`/`spa_` symbols that 1.6.11 all exports; libpipewire has no symbol
versions ([read], `nm -D` against the staged library). The ALSA plugin asks
for no configuration of its own, so it reads `client.conf`; the JACK
library reads `jack.conf`, both now 1.6.11's [unverified: neither a
`pipewire:` PCM nor a JACK client was opened with them]. The plugins
themselves are not rebuilt: alsa-lib finds them in its own folder of the
runtime. Native DSD itself has not run through this library: both of the
check's inputs say 1.6.11 inside the sandbox ([built]), and the stream on a
DAC is the owner's smoke [unverified].

Flathub: a Flathub manifest would carry the same module; Flathub's
reviewers have not been asked about a client library the runtime also
ships.
