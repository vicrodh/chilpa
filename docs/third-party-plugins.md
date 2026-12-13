# Third-party plugins

The [third-party catalog](https://github.com/vicrodh/chilpa-3rd-party-plugins) lists plugins by independent authors. Chilpa offers it by default next to the official catalog. Its plugins carry a **Third-party** tag in **Settings > Plugins**. The catalog README lists the current plugins, their authors, and the systems they run on.

A listed plugin passed Chilpa's validation: that exact package installs and works in Chilpa. That is not an endorsement, and nobody reviewed its code. Each plugin is its author's work and responsibility. Using it is the responsibility of whoever installs it.

## Rules for listing a plugin

1. **Open source**, with credit for the work it builds on. A closed-source plugin is only possible after discussing it with Chilpa's author and requires public Terms of Service and a public Privacy Policy.
2. **No piracy.** Strictly no stream-ripping tools.
3. **Credentials stay with their plugin.** Store them as the SDK's [Credentials](https://github.com/vicrodh/chilpa-plugins-sdk/blob/main/wiki/Credentials.md) page describes. A plugin never reads or tries to read another plugin's credentials.
4. **A person writes the pull request**, in plain text with no emojis, even if the plugin was generated with AI.
5. **Core changes go to Chilpa** as a pull request to this repository, justified as reusable by other plugins.
6. **Reverse engineering** is the plugin author's responsibility. Using the plugin is the responsibility of whoever installs it.
7. **Telemetry is optional and disclosed**: provide a switch in the plugin's settings, Terms of Service and a Privacy Policy from installation, and a README that explains where the data goes and disclaims liability.

See the catalog's [CONTRIBUTING.md](https://github.com/vicrodh/chilpa-3rd-party-plugins/blob/main/CONTRIBUTING.md) for the full text and how to submit a plugin.

## Other catalogs

Anyone can host a version-1 `index.json` and share its URL. Chilpa adds it next to the two catalogs. Those plugins are not validated by Chilpa, but they still need a valid manifest, a supported runtime, a compatible API version, and a matching checksum to install and run.
