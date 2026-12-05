# Chilpa 0.1.4

## Windows

  - Chilpa runs on 64-bit Windows, from a per-user MSI installer (no administrator rights) or a portable ZIP. The installer checks for the Microsoft Visual C++ runtime and says where to get it when it is missing.
  - Output through WASAPI, shared or exclusive. Exclusive mode opens the device in the track's own format.
  - DSD over DoP through exclusive WASAPI, on USB outputs only.
  - Native DSD through ASIO drivers, up to DSD256. A driver that exists only as 32-bit runs in a helper process of its own.
  - Plugins run in an AppContainer sandbox, with access only to what they were granted.
  - A notification area icon, the system's media controls, window tiling, and no sleep while music plays.
  - The builds are not code-signed yet: SmartScreen asks before the first start.

## Devices

  - Device sync is split into Device, Sync and Changes, with one profile selector.
  - Device shows everything on the player as cards or a list, filtered by origin: music this Chilpa sent, music another Chilpa sent, and files from elsewhere. Files can be marked for removal there; each origin asks for its own approval.
  - The player keeps a record of what Chilpa copied to it. A second computer recognizes that music and claims it instead of copying it again.
  - Albums whose files carry no picture get a cover.jpg from the library, beside their tracks. Covers you put there yourself stay.
  - A review shows covers, duplicates, the space a sync adds and the approvals it needs before anything is written. A sync that stops shows in Changes with its recovery.
  - When a desktop service keeps a player busy (KDE's kmtpd, GNOME's gvfs), Chilpa names it and offers to release the player.
  - A picture of your own for each player.
  - The screen folds for narrow windows and phone-sized screens.

## Tags and lists

  - Tags: your own words on tracks, albums and source items, kept by Chilpa and never written into files. A tag cloud, a pick bar, and the tags of a record under its header.
  - Occasion lists that fill themselves from the tags you choose, said as a sentence.
  - With the Mood plugin, suggestions of mood tags from the music itself.
  - Refine filters by tag.

## Playlists

  - Export a playlist as M3U8, XSPF or the importer's JSON, from its menu, the sidebar or its page (#45).
  - A note under a playlist's name when a source may refuse an emoji or a symbol in it.
  - The playlist importer is rebuilt as one column with its steps on the side. Review shows one line per song with its source, quality and confidence, and a song with other matches lets you pick among them.

## Media servers

  - Plex, Jellyfin and OpenSubsonic hear what plays from them and count a play once enough of it was heard; both are set per server in Playback settings (#51).
  - The local copy of an album wins over a server's whenever its folder is reachable (#57).
  - Offline music has its own row in Settings > Music servers.
  - Lyrics come from the music server when it keeps them (Jellyfin, and Navidrome or another OpenSubsonic server that offers them), and from the tags of an offline copy. Settings > Integrations > Lyrics that come with the music turns this off (#62).

## Playback

  - Volume normalization uses the loudness the music carries: ReplayGain tags, the R128 gain of Opus files, and the figures Navidrome, OpenSubsonic and Jellyfin report. Loudness from offers Auto (the default), Measured, Track and Album. Auto takes the album's gain for an album played in order and the track's otherwise; a track without a figure is measured (#55).
  - The audio path and the output panel say where the normalization gain comes from and how much it is, name the player's own volume when it changes the samples, and name the output as Settings does.
  - When another program holds an output asked for alone over PipeWire, Chilpa names that program instead of saying the output is gone.
  - When the output Chilpa plays on will not open, a play tries the sound server's default and then ALSA's PipeWire device before giving up.
  - DEB and RPM packages use the distribution's PipeWire and PulseAudio client libraries, and the AppImage uses them when the system has them. Playback that always failed on Fedora's RPM and on Ubuntu 26.04 works again (#56, #61).
  - Keep classical works together when shuffling, on by default: a work's movements move as one.
  - Smooth shuffle, off by default: each next track is close to the one before in genre, year, tempo and loudness.
  - Remember position in playlists and albums, off by default: Play on a list you left halfway asks whether to continue.
  - Radio and CDs follow the volume and mute.
  - A stream whose server fails a request partway asks again instead of ending the track.
  - The volume in the window, the desktop's media controls and a locked output stay in step.

## Library and metadata

  - Remove from library… takes an album out without touching its files; Settings > Library > Removed albums brings it back (#50).
  - What plays, scrobbles and shows in Now Playing uses the library's own data for a track, sidecar edits included (#49).
  - Delete sidecar in the metadata editor, and Ignore existing sidecars while sidecars are not allowed (#49).
  - Tracks without numbers are paired by file order, and the editor says when order decided (#49).
  - Replace… changes a text in one field across a record in one step.
  - The metadata editor marks each track's work in its table.
  - beets ranks an SACD's own editions first and scores each disc that matches. Chilpa tests only the beets it installed, warns about another one, and offers Update beets.
  - Every file and folder choice uses the system's dialog.
  - The wheel scrolls the albums again under any Group by (#63).
  - Track lists and Show composers sit together in Settings > Appearance > Track rows.

## Stats

  - History hides skipped listens until you show them, and takes a span of days.
  - Rankings of artists, albums and genres over any span, opened from the report.

## Plugins and integrations

  - Check for updates in the plugin list reads every repository again.
  - A pause is enough to update a plugin; the track resumes where it was (#59).
  - A Discover genre filter is kept for the plugin, not for the tab (#29).
  - Discord: choose what a server's member list shows under your name, the title, the artist or Chilpa (#41).
  - Process plugins can ask Chilpa for library and service reads.
  - On NixOS, the flake's package runs plugins that need the sandbox: it ships the sandbox's own system and the compatibility runtime (#64).

Physical DAC behavior, Windows drivers and portable players still need testing on each listener's own setup. Open an issue for anything that breaks.
