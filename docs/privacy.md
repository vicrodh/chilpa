# Privacy and offline use

Chilpa has **no telemetry**: no analytics, usage reports, crash reports, or tracking. Your library, listening stats, and settings stay on your machine.

Some optional features use online services. They run in the background and never delay playback. This page lists every request Chilpa itself makes, where it goes, what it sends, and how to turn it off.

## Offline mode

**Offline mode** blocks all network access for Chilpa and its plugins. It is enforced on every outgoing request, including redirects, so nothing gets around it. Updates are cancelled and remote streams stop. Local playback, DSP, and local or cached artwork and lyrics keep working. Install your plugins and download Mood models before turning it on.

## Chilpa's own services

| Service | What it is for | What it receives | Switch |
| --- | --- | --- | --- |
| `api.chilpa.app` | Artist biographies, similar artists, radio song covers, Last.fm scrobbling, Discogs searches, podcast directory signatures, and plugin read requests | Artist and track names, Discogs search text, your Last.fm session for scrobbles | **Chilpa proxy** |
| `lyrics.chilpa.app` | Lyrics, only when the track's file and source have none | Title, artist, album, ISRC, MusicBrainz ID, duration, and language | **Enable lyrics**, **Chilpa lyrics API**, and one switch per lyrics provider |
| `lyrics.chilpa.app` | Translation, when the lyrics have none in your language | Lyric lines, languages, title, and artist | **Translate lyrics** |
| `lyrics.chilpa.app` | Pronunciation (off by default) | Lyric lines, title, and artist | **Pronunciation** |
| `lyrics.chilpa.app` | Reporting wrong lyrics, only when you press it | Track, provider, and a fingerprint of the lyrics | none |
| `chilpa.app` | Genre images, checked against a digest shipped with Chilpa | File name | Offline mode |

Official builds sign requests to `api.chilpa.app` and `lyrics.chilpa.app`, and both refuse any other build ([forks](../FORKS.md)). The signature covers the time, method, host, and path using the same key in every copy of Chilpa. It carries no user, account, or installation ID. Like any web server, these two see your IP address.

## Metadata and artwork

| Service | What it is for | What it receives | Switch |
| --- | --- | --- | --- |
| MusicBrainz | Artist relationships, release metadata, artist network, which record label a name is, and the missing pictures of the library's artists, composers and musicians while the library is analyzed | Artist names or MusicBrainz IDs; for a label, its name and, when several share it, the title and artist of up to two of your albums | **Use MusicBrainz** |
| Cover Art Archive | Covers in the metadata editor and for Discord | MusicBrainz IDs or album name | **Use MusicBrainz** |
| Wikidata and Wikimedia Commons | Artist portraits and the logos of record labels | MusicBrainz IDs or artist names | **Use MusicBrainz** |
| Wikidata and Wikipedia | An artist's biography, only when you press Search Wikipedia | The artist's Wikidata ID and article title | **Use MusicBrainz** |
| fanart.tv | The logos of record labels, artist portraits where Wikimedia Commons has none, and backgrounds of artist, composer, conductor, orchestra and ensemble pages, listed through `api.chilpa.app` and downloaded from fanart.tv | MusicBrainz IDs | **Artist backgrounds**, and **Use MusicBrainz** for portraits and logos |
| Discogs | Metadata and covers, through the proxy or with your own Discogs account | Artist, title, and catalog number | **Look records up in** |

Covers and images that a source or plugin points to are downloaded from that address, only while Offline mode is off.

## Scrobbling

Nothing is sent until you connect an account. Once connected, a track is reported as now playing when it starts, and scrobbled after half the track or four minutes has played. Offline listens are sent later.

| Service | What it receives | Switch |
| --- | --- | --- |
| Last.fm, through `api.chilpa.app` | Artist, track, album, duration, track number, MusicBrainz recording ID, time | **Send to Last.fm** |
| ListenBrainz | The same listen, with your token | **Send to ListenBrainz** |
| Libre.fm | The same listen | **Send to Libre.fm** |
| A GNU FM or Koito server | The same listen, to the address you enter | **Send to GNU FM**, **Send to Koito** |

## Updates and plugins

| Request | Where | When | Switch |
| --- | --- | --- | --- |
| Update check | GitHub's API, for this repository's releases | At launch, in the AppImage and macOS app | **Check for new releases on launch** |
| Update download | This repository's release files, checked against their digest | Only when you start the update | none |
| Release notes in What's new | GitHub's API | When you open What's new | Offline mode |
| Plugin catalogs | `raw.githubusercontent.com`, for the official and third-party catalogs; any catalog you add, at its own address | Once a day, and when you open or refresh **Settings > Plugins** | Offline mode; remove a catalog you added |
| Plugin packages | The address in the catalog, checked against its SHA-256 | Only when you install or update a plugin | none |

A plugin can reach only the hosts it declares and you approve. Each plugin's README describes what it sends and anything it downloads on its own, such as Mood's models. Disabling a plugin stops its requests.

## Things that become public

Two features upload to services where anyone with the link can open the file:

- **Upload (public)** in diagnostics posts the log bundle you reviewed to `bpa.st` only when you press it. The upload expires after a week.
- **Upload covers to Litterbox** sends only the cover image to `litterbox.catbox.moe` when Discord Rich Presence needs a cover with no public address. **Keep uploads for** sets how long it stays there.

## Your local network only

- **Discord Rich Presence** talks to the Discord app on your computer, never to the internet. It is off by default.
- **Casting** finds receivers on your local network and streams to them.
- **Media servers** are reached only at the addresses you enter, with the credentials you give.

## Optional installs

**Install beets** downloads its packages from the Python Package Index and checks their hashes. It runs only when you press **Download and install**.

## How requests identify themselves

Requests identify themselves as Chilpa, some with its version and `chilpa.app`. None carries an identifier for you or your installation.
