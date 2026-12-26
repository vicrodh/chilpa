# Forks of Chilpa

Chilpa is MIT, and every fork is welcome: change it, rename it, ship it. The same goes for other frontends built on its crates. Keep the copyright notice in [LICENSE](LICENSE), as the license asks.

There is one thing to consider before you distribute yours: **please do not use Chilpa's online services.** `api.chilpa.app` and `lyrics.chilpa.app` run on limited quotas and provider keys meant for official Chilpa builds.

## What happens in your build

Official builds sign their requests with a key. A build made from source has no key, so both services answer it with a 403. Playback, your library and your own music servers do not need them. These features do:

- `api.chilpa.app`: Last.fm, Discogs without an account of your own, artist biographies and backgrounds, podcast search and playlist import.
- `lyrics.chilpa.app`: online lyrics, translation and pronunciation. Lyrics in your files or from your music server still work.

If the build is only for you, turn off **Chilpa proxy** and **Chilpa lyrics API** in **Settings > Integrations**.

## If you distribute it

1. Deploy your own copy of the [API proxy](https://github.com/vicrodh/chilpa-api#forks) and the [lyrics service](https://github.com/vicrodh/chilpa-lyrics-service#forks) with your own provider keys. Cloudflare's free plan is enough to start.
2. Search the source for `api.chilpa.app` and `lyrics.chilpa.app`, and replace both addresses with yours.
3. Keep your tests and CI away from the official services. A refused request still counts against their daily limit, and past it lyrics can stop for everyone. Set `CHILPA_LYRICS_SERVICE` to a local address, such as `http://127.0.0.1:9`, or turn on **Offline mode**.
