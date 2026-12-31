# 0.1.7

Moods, covers of your own and a safer Device Sync, plus a long list of fixes; see the full [ChangeLog](https://github.com/vicrodh/chilpa/blob/v0.1.7/docs/v0.1.7/CHANGELOG.md).

## New Features

  - Moods: mixes made from how your own files sound, worked out on your computer.
  - Create cover: make a cover for a playlist or an album from its art, an image of yours or its title alone.
  - Animated covers, on the album page and in the immersive view.
  - Details: a panel with the people, label and links behind an album.
  - Themes: Gruvbox Dark, Redmond 98 and Cupertino, and themes you can import, export and mark as favorites.
  - HE-AAC files and stations play at their real sample rate.
  - Favorites filter in Library, Albums and Tracks (#107).

## Improvements

  - Device Sync says what it will do and how long it takes, checks each copy from the card and ejects it.
  - Lossy tracks show their bitrate, and the quality tooltip says what was converted.
  - Go to source scrolls to the track that plays (#118), with shortcuts for its album, artist and source.
  - Label pages show their logo, and you can choose another.
  - Search on request for missing label logos, composer pictures and album covers.
  - Composers and works are named in letters you read.
  - The player bar slides from one track to the next, and long albums scroll smoothly.

## Bug Fixes

  - Fixed DSD being sent as PCM on Windows to DACs that use their maker's driver (#121).
  - Fixed plugins not starting on openSUSE (#122).
  - Fixed the library losing its place after playing an album and going back (#78).
  - Fixed casting to a DLNA renderer while a VPN is on (#48).
  - Fixed album art missing on Chromecast.
  - Fixed 32-bit ASIO drivers not loading on some Windows computers.
  - Fixed scans that failed again and again after a file took the place of a deleted one.

Thank you to everyone who opened issues: @mawewo (#48), @FossKay (#74), @am4c130d (#78), @gilleswaeber (#107), @domdo452 (#118), @hellion96 (#121) and @Snakefinger13 (#122). And to the contributors: @XOKIX (#112), @domdo452 (#113), @jkas6607 (#115, #116) and @aclater (#123).
