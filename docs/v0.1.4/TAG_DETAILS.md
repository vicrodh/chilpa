# 0.1.4 - Tags & Windows

272 changes since 0.1.3. Chilpa now runs on Windows, keeps a portable player in step the way the player itself keeps it, and builds lists from your own tags.

## Highlights

  - Chilpa on Windows. A per-user MSI installer and a portable ZIP, with shared and exclusive WASAPI output, DSD over DoP to USB DACs, and native DSD through ASIO drivers, 32-bit-only drivers included. Plugins run inside a Windows AppContainer sandbox. Chilpa sits in the notification area, answers the system's media controls and keeps the computer awake while music plays. The builds are not code-signed yet, so SmartScreen asks before the first start. 
  - Device sync, rebuilt. Device, Sync and Changes in one screen. The player keeps its own record of what Chilpa copied, so two computers recognize each other's music instead of copying it again. Everything else on the player shows with where it came from, and can be removed with one approval per origin. Albums with no embedded art get a cover.jpg beside their tracks. When a desktop service holds the player, Chilpa names it and offers to release it.
  - Tags. Put your own words on tracks and albums, browse them as a cloud, and make occasion lists that fill themselves from the tags you pick. With the Mood plugin, Chilpa suggests mood tags from the music itself.
  - Playlists in and out. Export any playlist as M3U8, XSPF or the importer's JSON (#45), and a rebuilt importer that lets you pick among each song's matches.
  - Media servers count your plays. Plex, Jellyfin and OpenSubsonic hear what plays from them and count a play once enough of it was heard (#51). The local copy of an album now wins over a server's (#57).
  - Loudness and lyrics from the music. Normalization takes the ReplayGain and R128 gain your files carry and the loudness your media server reports (#55), and lyrics come from the server or an offline copy (#62).
  - A fresh install always plays. Packages use the system's PipeWire and PulseAudio libraries, which fixes playback that failed on Fedora's RPM and on Ubuntu 26.04 (#56, #61), and an output that will not open falls back to the sound server's default.

Thank you to everyone who opened issues: @Rollbacke (#29, #51), @RondoRevolution (#41, #45, #55, #57), @Thorazin (#49, #50), @Cattol00 (#56), @silverbeetles (#59), @brandonkendall-sec (#61), @KOXXPL (#62) and @vepain (#63). And to @eliappo and @jakumule, who made the plugin sandbox run on NixOS (#64).

---
