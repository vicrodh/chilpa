# Plugins

Plugins add sources and features to Chilpa, including radio, podcasts, DSP presets, a graphic EQ, playlist import, and local mood analysis.

## Installing a plugin

Install plugins from **Settings > Plugins**: press **Install**, switch the plugin on, and approve the permissions it declares. Nothing installs or switches on by itself. Each download is checked against its SHA-256 checksum before unpacking.

The [official catalog](https://github.com/vicrodh/chilpa-plugins) is built in and works offline. **Refresh** fetches the current list. The [third-party catalog](third-party-plugins.md) lists plugins by independent authors, tagged **Third-party**. You can add any other catalog by URL. **Install from ZIP…** takes a package downloaded by hand.

## Official plugins

| Plugin | What it does | Runs as |
| --- | --- | --- |
| Radio | Stations from Radio Browser. No account. | WASM |
| Podcasts | Shows and episodes from PodcastIndex. No account. | WASM |
| DSP | Equalizer, crossfeed and listening presets, with 8,772 measured headphone profiles. | WASM |
| Playlist Importer | Imports public playlists and playlist files, and matches their tracks to your sources. | Process, Linux x86_64 and macOS Apple Silicon |
| Mood | **Experimental.** Mood and similarity from local audio, with offline models. Nothing is uploaded. | Process, Linux x86_64 |
| Nest | **Experimental.** CD shelves and an optional player deck. | Process, Linux x86_64 |

## How plugins run

A plugin runs in one of two ways:

- **WASM.** The plugin runs inside Chilpa in Wasmtime. It can only use the calls the host gives it: HTTP to the hosts it declares, storage, the clock, and the log. It needs nothing extra and works on every system.
- **Process.** The plugin is a separate program that talks to Chilpa over JSON-RPC. On Linux, Chilpa confines it with `bubblewrap`; unprivileged user namespaces must be on, and Chilpa must not run as root. On macOS, Chilpa confines it with Seatbelt. Each platform needs its own package, and the catalog shows only the ones yours can run.

Every plugin declares its permissions in its manifest, and Chilpa asks you to approve them before switching the plugin on.

Nest is the exception: its QML and native helper run inside Chilpa with the same privileges as the application.

## Writing a plugin

Start with the [Plugin SDK](plugin-sdk.md).

**Agent Skill.** I spent the time working on the SDK so you won't have to if you want to develop a plugin. For example, I included a skill in the SDK repository that's compatible with the most popular agents (Claude, Codex, Kimi). As a result, I used a streaming service integration as a proof of concept and ended up with a functional plugin that's fully integrated with Chilpa in 3–4 hours (and a few hundred thousand tokens, to be honest).
