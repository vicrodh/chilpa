# 0.1.6 - Labels & Blacklist

Two big features: Labels and Blacklist; tons of QoL improvements and even more tons of bugfixes, see the full [ChangeLog](https://github.com/vicrodh/chilpa/blob/v0.1.6/docs/v0.1.6/CHANGELOG.md).

## New Features

  - Labels: a screen for the labels behind your albums, with their logos.
  - Blacklist: block artists, albums and genres everywhere in Chilpa (#86).
  - Smart playlists that fill themselves from rules, and four new playlists each week on Home.
  - CUE sheets, DST-compressed DSDIFF files and vinyl sides.
  - Composers by period, performers and instruments for classical music.
  - Infinite play brings in more like the last track when the queue is about to end.
  - Copy music from your own servers to a portable player.

## Improvements

  - Each output device keeps its own settings, and Chilpa returns to it when it comes back.
  - Your servers take a second address for away from home, and can convert to Opus on slow networks.
  - Artist pages have a wide picture, genres, and a biography you can edit.
  - Drag tracks to the queue and to playlists (#96), and choose the columns of the Queues screen.
  - Join separate albums as the discs of one from the metadata editor.
  - Add a DLNA renderer by its address. BluOS players are experimental.
  - Lyrics word by word from Navidrome and Jellyfin (#88).

## Bug Fixes

  - Fixed plugins not starting under Flatpak 1.16 (#108).
  - Fixed tracks from some plugins not playing on Windows (#89).
  - Fixed the player freezing when an output takes no audio (#87, #93).
  - Fixed Next skipping a track when pressed in the last seconds of another.
  - Fixed the queue losing its order when shuffle is turned off.
  - Fixed recordings and composers of classical works showing more than once (#91, #94, #97).
  - Fixed AVIF covers from media servers not showing (#79).

Thank you to everyone who opened issues: @LucasLaprad (#79, #87, #90), @TobiasSekan (#84, #85, #86), @XOKIX (#88, #103), @Hakurye (#89), @jkas6607 (#91), @neurochaotic (#93), @aciupitu (#96), @stevenghill (#98, #109), @gilleswaeber (#107) and @IdrissaD (#108). And to the contributors: @jkas6607 (#94, #95, #97, #102, #106), @onlycs (#101) and @olivierlemoal (#83).

This is probably the last release of the year, so happy holidays to everyone!
