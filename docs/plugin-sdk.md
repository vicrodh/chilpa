# Plugin SDK

Everything needed to write a Chilpa plugin is in [chilpa-plugins-sdk](https://github.com/vicrodh/chilpa-plugins-sdk): the WASM protocol, the Rust SDK, a host test fixture, the process plugin contracts, and the wiki.

## Pick a runtime

| Runtime | Interface | Use it when |
| --- | --- | --- |
| WASM | `chilpa-plugin-api` messages and `chilpa-plugin-sdk` exports | The host's HTTP, clock, log, and storage calls are enough. |
| Process | JSON-RPC 2.0, one object per line | You need native libraries, or the plugin handles its own account. |

Both use a `manifest.json` with `api_version: 1`. A process plugin also returns `protocol: 1` in `initialize`. The Rust SDK covers WASM only.

## Where to start

The wiki pages live in the SDK repository, so they change in the same review as the code:

- [WASM quickstart](https://github.com/vicrodh/chilpa-plugins-sdk/blob/main/wiki/WASM-Quickstart.md), with a runnable `hello-source` example
- [Native process plugins](https://github.com/vicrodh/chilpa-plugins-sdk/blob/main/wiki/Native-Plugins.md)
- [Manifest and permissions](https://github.com/vicrodh/chilpa-plugins-sdk/blob/main/wiki/Manifest-and-Permissions.md)
- [Credentials](https://github.com/vicrodh/chilpa-plugins-sdk/blob/main/wiki/Credentials.md)
- [Packages and catalog](https://github.com/vicrodh/chilpa-plugins-sdk/blob/main/wiki/Packages-and-Catalog.md)
- [Compatibility and testing](https://github.com/vicrodh/chilpa-plugins-sdk/blob/main/wiki/Compatibility-and-Testing.md)

After `hello-source`, read [Radio](https://github.com/vicrodh/chilpa-pg-radio), a real source with no account. It declares only the network and storage it uses and tests against recorded replies. [Podcasts](https://github.com/vicrodh/chilpa-pg-podcasts) also needs no account, but Chilpa's proxy holds the secret and signs its directory calls.

## Pin the SDK

Pin the SDK to a reviewed commit or tag, never `main`. Chilpa vendors `chilpa-plugin-api` at the `protocol-4` tag, with the pin in [`vendor/chilpa-plugin-api/ORIGIN.json`](../vendor/chilpa-plugin-api/ORIGIN.json). That tag is an SDK revision, not API version 4.

## Authoring skill

[`skills/create-chilpa-plugin`](https://github.com/vicrodh/chilpa-plugins-sdk/tree/main/skills/create-chilpa-plugin) is an agent skill for writing plugins. It reads the right wiki page, checks the host contract, and verifies permissions, compatibility, and integration before calling a plugin ready. It does not install or publish anything. Copy the whole directory, including `references/`, into your agent's skills directory.

## Publishing

You can publish a finished plugin to the [third-party catalog](third-party-plugins.md) or to your own catalog. Your own catalog is a version-1 `index.json` in your repository. People add its URL in Chilpa.
