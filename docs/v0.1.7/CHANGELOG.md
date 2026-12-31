# Chilpa 0.1.7

## Moods

  - Moods has its own page and sidebar entry. It listens to the music files on this computer and makes five mixes from how they sound: Happy, Party, Relaxed, Melancholic and Intense. Nothing is uploaded.
  - It is off until it is turned on, from its page or from Settings > Moods. The question before it says what will be downloaded and how large it is.
  - The mixes appear while the analysis goes on, and what you play is analyzed first.
  - Not this one takes a track out of a mood, and it stays out.
  - Settings > Moods has the speed of the analysis, a pause and Remove what Moods learned.
  - Infinite play and Play a mix like this use the analysis for the tracks on this computer, so they work without a network.
  - Moods needs the Mood 0.1.4 plugin, which it offers to install or update.

## Covers

  - Create cover, in the menu of a playlist's or an album's cover, makes one from its covers, the artist's portrait, an image from disk or the title alone, with several layouts, palettes and designs. A cover made here can be edited later. Your files and the source's own cover are not touched.
  - Animated covers, off by default in Settings > Appearance, moves the WebP or GIF beside an album's files, or the one its server gives, on the album page.
  - Animated covers in the immersive view, off by default, plays the video in an album's folder over its cover. It needs Linux with OpenGL and uses much more of the machine than a still cover.
  - Settings > Library > Missing pictures searches on request for label logos, composer pictures and album covers. What is found is kept with your data, and clearing the cache does not remove it.
  - The collage of a playlist with tracks from several sources uses covers from all of them.
  - Pictures already on disk show at once instead of waiting for searches in progress.
  - Artists of the same name are told apart by the records in the library.
  - Genre pictures are kept, and a page of them is fetched ahead.

## Albums, labels and classical music

  - Details, a panel beside the queue and the lyrics, shows who is on an album, its label and links to its pages elsewhere. It opens with the book and headphones button.
  - A label's page shows its logo, and its picture menu searches for one, takes one from disk, or shows none.
  - The labels on an artist's page open their page.
  - The header of a work shows how long it lasts, with Play and Queue always there, and a line marks where the work ends.
  - A work split by its acts, scenes or catalogue number is one row in Compositions (#115), and Compositions loads much faster.
  - A classical composer is recognized by each track, not by the record.
  - Settings > Library > Names of composers and works chooses the alphabet a lookup writes them in: the ones your language writes, as MusicBrainz gives them, or Latin letters.
  - Barcodes with a leading zero find their release (#116).

## Library and playback

  - HE-AAC files and stations play at their real sample rate instead of half of it.
  - Lists show the bitrate of lossy tracks, such as AAC 96 or MP3 320. The library reads those files again once.
  - The quality tooltip says what was converted on the way to the output.
  - Library, Albums and Tracks can be filtered by favorites (#107).
  - Playing an album and going back keeps the library's place (#78).
  - Go to source brings the playing track into view (#118). There are shortcuts for the album, the artist and the source of what plays, and `:go source` (#113).
  - The player bar slides from one track to the next.
  - Albums with many works scroll smoothly.
  - Queues past 100,000 tracks are kept whole.
  - A Next pressed just before the output changes is not lost.
  - A file that moves keeps its plays and favorites in more cases, and a scan no longer fails each time after a file takes the path of a deleted one.
  - The explicit mark of OpenSubsonic servers is read, so Hide explicit applies to their tracks after the next sync.

## Devices

  - Device Sync says before it starts how many files it adds, updates and removes, and warns when more than half of the music would leave the player.
  - It shows the speed and the time left, and keeps the computer awake while it copies.
  - A file that fails is skipped and listed at the end, and the rest goes on.
  - Copies are verified by reading them from the card.
  - Files over 4 GB are reported before copying to a FAT32 card.
  - When space is short, what leaves the player is removed first.
  - A mounted card or player can be ejected from Chilpa.
  - The discs of an album show as one album.

## Casting

  - Album art shows on Chromecast (#123).
  - A DLNA renderer at home is given an address it can reach while a VPN is on (#48).

## Appearance and settings

  - Three new themes: Gruvbox Dark (#112), Redmond 98 and Cupertino.
  - Themes can be imported, exported and marked as favorites, which are listed first.
  - Changing section in Settings no longer rebuilds the page.
  - The shelves of Home show while newer data is on its way, and Home no longer asks for a folder when the music comes from a server.
  - Menus without a search box can be used with the arrow keys and Enter.
  - Plugin icons are sharp on HiDPI screens and keep their colors (#74).

## Plugins

  - Plugins start on openSUSE, where they had no access to the system's certificates (#122).

## Windows

  - DSD over DoP reaches USB DACs that use their maker's driver, and native DSD over ASIO no longer waits for the exclusive switch (#121). DoP was tested on a USB DAC with the Windows driver, and ASIO was not tested on a device.
  - The 32-bit ASIO host no longer needs the x86 Visual C++ runtime.
