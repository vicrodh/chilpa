# 0.1.6 - Labels & Blacklist

402 changes since 0.1.5, 216 of them fixes. Labels get a screen of their own, a blacklist hides the artists, albums and genres you do not want to hear, and playlists can write themselves from rules. Two big features: Labels and Blacklist; tons of QoL improvements and even more tons of bugfixes.

This is probably the last release of the year, so happy holidays to everyone!

## Highlights

  - Labels. A screen for the labels behind the albums in your library, as a grid or as a sidebar with an A-Z index and the albums of the chosen label beside it. Composers has the same view.
  - Blacklist. Block an artist, an album or a genre with its subgenres, and it leaves the library, search, Home and suggestions, from local files, media servers and plugins alike. It is skipped when a list plays, and one switch turns the whole blacklist off (#86).
  - Smart playlists. Rules, an order and a limit, run each time you open them. Home adds four playlists of the week, and Refine can save a query as one.
  - CUE sheets, DST and vinyl sides. An album in one file with its sheet plays as separate gapless tracks, DSDIFF files compressed with DST play, and A1 and B12 sort by side.
  - Classical music. Conductors, orchestras and ensembles have their own tabs in Compositions, works show their sections and movements, and one composer is one person however the tags spell the name (#94, #95, #97, #102).
  - A queue that keeps going. Infinite play brings in more like the last track, the Queues screen lets you choose its columns, and tracks can be dragged to the queue and to playlists (#96).
  - Each output with its own settings. Exclusive mode and DSD mode stay with the DAC they were chosen for, and Chilpa follows outputs as they are unplugged and come back. An output that takes no audio no longer freezes the player (#87).
  - Your own servers. A second address for away from home, conversion to Opus on slow networks, the queue kept on the server, word-by-word lyrics (#88), and music copied from a server to a portable player.
  - Casting. Add a DLNA renderer by its address when it is not found. BluOS players are offered as experimental: they were tested only against a simulated player.
  - Plugins start again under Flatpak 1.16 (#108), and tracks a plugin serves from its sandbox play on Windows (#89).

Thank you to everyone who opened issues: @LucasLaprad (#79, #87, #90), @TobiasSekan (#84, #85, #86), @XOKIX (#88), @Hakurye (#89), @jkas6607 (#91), @neurochaotic (#93), @aciupitu (#96), @stevenghill (#98, #109), @gilleswaeber (#107) and @IdrissaD (#108). And to @jkas6607, who worked on classical works, recordings and composers (#94, #95, #97, #102) and on the lyrics' translation (#106), @onlycs, who let plugins serve a track through their own channel (#101), and @olivierlemoal, who made the artist in a plugin's list open their page (#83).
