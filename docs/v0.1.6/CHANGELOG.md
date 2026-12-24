# Chilpa 0.1.6

## Labels

  - Labels has its own screen and sidebar entry. It lists the labels that released the albums in the library, with the number of albums each one opens.
  - Labels and Composers offer a sidebar view beside the grid: an A-Z index and the list on one side, the albums of the chosen name on the other. The choice is kept for each screen, and Back returns to the same name and place.
  - Labels sort by name or by most albums.
  - The label in an album's header opens its page.
  - Labels show their logo when fanart.tv or Wikimedia Commons has one. Among labels that share a name, one of your albums tells which it is.

## Blacklist

  - Block an artist from the More menu of their page, an album from its menu, and a genre from its page or its tile (#86).
  - What is blocked leaves the library, search, Home, genre pages, similar artists and suggestions, whether it comes from local files, a media server or a plugin. Blocking a genre blocks its subgenres.
  - Blocked music is skipped when it plays from a list, does not come in through Infinite play and is not copied to a portable player. A record opened by itself still shows all its tracks.
  - Settings > Blacklist opens the manager, with a tab each for artists, albums and genres, search, an unblock for each entry, Clear All and a switch that turns the whole blacklist off without losing it.
  - The page of a blocked artist or genre says so and offers to show it again.

## Classical music

  - Composers has tabs for Periods and Performers. Periods shows the composers in the library on a timeline, from contemporary music back to the Middle Ages. Performers shows the conductors, soloists, orchestras, choirs and ensembles of the classical works, the most recorded first, and Explore opens the whole list of each.
  - Compositions has a tab for Instruments, which lists the classical works under the instruments their titles, or their credits, say they are for.
  - Works read three levels, work, section and movement, from the tags, with catalogue number, year and instrumentation when they are known. An album shows headers for a work and its sections.
  - Album headers name conductor, orchestra, ensemble, choir and soloists, and each name opens its page. A joined album artist is left out when everyone in it is already named with a role.
  - Compositions sort by name, composer or number of recordings, and group by composer or album.
  - A work's recordings are counted by album, so a movement that credits another soloist no longer splits a recording (#91, #94).
  - Work titles and movements are read from more tag and title styles (#95).
  - The spellings of one classical composer are one person in Composers and Compositions (#97), and a source's album by several composers gives each track its own when that is known (#102).
  - Composers that Navidrome and Jellyfin send reach Composers and Compositions. Navidrome also gives conductors, orchestras, ensembles and choirs, and from 0.63 works and movements. They come in with the next sync.
  - The metadata editor and the tagger read and write the work, movement and role fields. Fill empty fields only leaves every value already there, and a release that contradicts the files fills nothing.
  - Mark works and credits, in the metadata editor's look up, marks every work, composer and performer a release proposes in one click. A release found with beets brings its works and credits too.

## Playlists

  - Smart playlists: rules over the library, an order and a limit, run each time the page opens. They start blank or from a template, and can be saved as a static playlist or exported. Refine saves a query as a smart playlist when rules can say it.
  - Home shows four playlists of the week, chosen again each Monday: never played, most played, played in the last 7 days and added in the last 30 days. Any of them can be saved.
  - Settings > Navigation > Playlists has Show playlists in the sidebar. With it off, Playlists is a single entry that opens their page; both can also be shown.
  - Show folders, in the menu of the sidebar's playlists, lists every playlist at one level when it is off.
  - Tracks can be dragged from any track list to the queue or to a playlist in the sidebar.
  - A source's playlist can be reordered by dragging when the source allows it.
  - Export offers M3U beside M3U8.
  - The queue is saved as a playlist through the same form as a new one, with description, picture, tags and folder.

## Queue

  - The Queues screen lets you choose its columns: number, composer, genre, label, year, source, rating, quality, format, bit depth, sample rate and favorite. The panel with what is playing folds away and stays as it was left.
  - Infinite play, in the queue's foot, brings in 25 more tracks like the last one when the queue is about to end. Play a mix like this, in a track's menu, does the same from one track.
  - The side queue reorders by dragging (#96).
  - Play leaves shuffle as it was. With shuffle on, a list starts at its first track and the rest is shuffled; it no longer turns shuffle off.
  - Turning shuffle off gives back the order the queue had, a hand-made one included, and a queue that ended does not start again with the track that just played.

## Local files

  - CUE sheets: an album kept as one file with its sheet shows, plays and seeks as separate tracks, gapless between them. The file is listed once. Edits to those tracks go to a sidecar, and they cannot be cast or copied to a player yet.
  - DSDIFF files compressed with DST play, as DSD or converted to PCM.
  - Vinyl and tape numbers such as A1 and B12 are read, shown and sorted by side and place.
  - A track's ARTISTS field files it under each of those artists.
  - Covers in a folder named Covers, Artwork or Scans beside the album are found.
  - Names sort in natural order everywhere: B2 before B10, and accents with their letter. Artists sort without a leading "The", "A" or "An", or by their sort tag.
  - Setting or clearing the cover of an M4A replaces the old picture instead of leaving it in the file.
  - An SACD set whose cover sits above its disc folders shows it in the player bar and in Queues while it plays.
  - Join as discs of one album, in the menu of several selected albums, opens them together in the metadata editor with one title and their discs numbered, and saves them as one album. Their folders have to share the folder above.
  - Saving the metadata editor joins or splits a record's discs at once, SACD images included, without waiting for a rescan. An image that says it is disc 1 of 1 no longer stays apart after being numbered.
  - The metadata editor reads and writes loudness gains and peaks, and Track info and Album info show them.
  - Track info shows the composer, work, label and credited performers of a track inside an SACD image, on a CUE sheet or on a server, and whatever a sidecar changed, without asking MusicBrainz.
  - Your own tags can be a column in Library.
  - Files opened from the file manager start playing at once.

## Audio output

  - Chilpa keeps the settings of each output device: exclusive mode, DSD mode and the rest go with the DAC they were chosen for, and a device without settings of its own plays on safe ones.
  - When the output in use is unplugged, what plays pauses and the next play goes to another output. When a chosen device comes back, Chilpa returns to it. A button beside Output device lists the outputs again. On macOS and Windows this still needs testing.
  - In shared mode on PipeWire, with Lock output device on or with the HiFi Wizard's rule for Chilpa in place, the graph follows each track's rate when the card lists that rate.
  - An output that takes no audio for 5 seconds fails with the reason instead of freezing the player until a restart (#87, #93).
  - The HiFi Wizard no longer turns conversion off on the DAC for every program, only for Chilpa. It finds the files of an earlier run and gives the command that switches them off.
  - Native DSD through PipeWire keeps the last moment of music before a pause.
  - A Next in the last seconds of a track goes to the next track instead of skipping one.
  - Normalization offers more targets, from -11 to -26 LUFS, also in the playback options. A track of unknown loudness starts lowered instead of at full level.
  - The audio path lists every change to the signal in the order it is made.

## Media servers

  - Lossless files can be converted by an OpenSubsonic or Jellyfin server to Opus, always or only away from home, at 96 to 320 kbps. A converted track says so and is never shown as bit-perfect.
  - An OpenSubsonic or Jellyfin server takes a second address for away from home, and headers for a proxy in front of it.
  - Rescan the server's library asks a Subsonic, Jellyfin or Plex server to read its files again, and syncs when it is done.
  - Jellyfin servers on the network are found when one is added, and star ratings go both ways.
  - The queue can be saved to an OpenSubsonic server and picked up from it, and plays heard while the server does not answer are counted later.
  - Radio lists the stations kept on OpenSubsonic servers.
  - An artist's biography and similar artists come from the server when it has them.
  - Lyrics synced word by word on Navidrome and Jellyfin arrive word by word (#88).
  - Covers a server sends as AVIF show (#79), and so do the covers of Subsonic playlists.

## Casting

  - BluOS players show in the output menu as experimental. They were tested only against a simulated player; groups are not supported.
  - Not listed? Add it manually… adds a DLNA / UPnP renderer by its IP address, host name or description URL, and a BluOS player by its IP address, for devices on another network or VLAN.
  - A pause at the very end of a track holds the next one.
  - A Chromecast that answers on IPv6 first is reached over IPv4.

## Devices

  - Playlists, albums and tracks from your own media servers can be copied to a portable player. The songs are downloaded once the review is approved, and one already on the player is not asked for again. Streaming services are left out.
  - Sync to device… is in the menus of playlists.

## Lyrics

  - Change source lists what each source has for the track, and the choice is kept.
  - The translation stays shown from one track to the next, and is off again when Chilpa opens (#85, #106).
  - Show full lyrics before sync starts, off by default, in Settings > Integrations > Lyrics.
  - The wheel scrolls the lyrics.

## Player and appearance

  - The pages of artists, composers, conductors, orchestras and ensembles have a wide picture behind them, from fanart.tv. Artist backgrounds under Settings, Appearance turns it off.
  - The page of an artist keeps its layout from one source to another, and a wide picture found for one of them shows in all.
  - An artist's page in a source lists the genres of its records there, or those of your files when the source gives none.
  - An artist without a free portrait shows the one from fanart.tv.
  - Analyzing the library also looks for the missing pictures of artists, composers and musicians.
  - Find image, in the menu of an artist's or a composer's picture, looks for one right away.
  - Edit biography, in the same menu and under More, writes an artist's biography by hand, deletes it or reads it from Wikipedia.
  - Biographies, similar artists and connections are kept, so a page seen before shows them at once.
  - Appears On lists the records that credit someone as conductor, soloist or player.
  - Very large artist pictures from a source show instead of an empty circle.
  - The main menu has Library, with Folders, Self-hosted servers and Resync everything.
  - The favorite of what plays is on the player bar and the mini player (#107).
  - The player bar shows when a track is on its way.
  - The mini player comes back from the tray as itself, and the tray offers Back to Full Player.
  - Dynamic backgrounds change smoothly from one cover to the next (#90).
  - Accents in amber, green and violet that follow the light or dark theme, and one of your own.
  - The menu of a cover or an artist's picture removes, views and saves it, instead of asking for a new one every time.
  - Scrollbars end above the floating player.
  - A genre's page can order and hide its sections, as Home does, and a record's suggestions from a source take two rows (#84).

## Plugins and integrations

  - Plugins start again in the Flatpak on systems with Flatpak 1.16 (#108). This was reproduced and tested without a 1.16 system.
  - On Windows, tracks a plugin serves from inside its sandbox play (#89). The plugin has to support it, so update it too.
  - A plugin can serve a track through its own channel, with no local server (#101).
  - A plugin that is turned off no longer shows its playlists, cards or imported collection; all of it returns when it is turned on.
  - When a plugin reports that its service is down, Chilpa names the source instead of only skipping its tracks (#98).
  - The diagnostic report says why a plugin failed, with private data masked, and is reviewed before it is copied or uploaded (#98, #109).
  - A plugin's settings no longer blink while it waits for a sign-in.
  - A display plugin opens again after it was closed.
  - A display plugin is listed with the library's pages in the sidebar, not under Streaming.
  - In a plugin's collection shown as a list, the artist (#83) and the album open their pages.
  - Search filters list only the sources a search asks, and covers in the results show on Windows.
  - The metadata tagger uses beets 2.15.0. Settings offers Update beets when Chilpa installed the earlier one.
  - Packagers can link the system's libopus with `--no-default-features` (#103).
  - About credits jkas6607 and onlycs for their code in this release.

## Performance

  - Memory freed by streaming and by native plugins goes back to the system, on Linux.
  - Dialogs, panels and menus are built when they are first opened, and the program itself is smaller, so Chilpa starts with less memory.
  - Changing a preference no longer waits for the disk.
  - Shuffling a very long queue no longer holds the window, and Library's years load faster.

Output switching on macOS and Windows, BluOS players and other renderers, plugins under Flatpak 1.16 and music copied from a server to a player still need testing on each listener's own setup. Open an issue for anything that breaks.
