# Chilpa 0.1.5

## Plugin collections

  - A plugin's collection shows as a list or a grid. Chilpa picks the shape from what the collection holds, a switch in its controls changes it when both fit, and the choice is kept for each plugin and view (#74).
  - Lists have their own rows for tracks, records, playlists and mixed feeds. The track that plays is marked, and a click opens a record or a playlist.
  - A list filters by its column names, as Tracks does: each name opens a checklist, the active filters sit above the names, and a line says while the list is still being read. Filters are kept for each plugin and view, and the grid shows the same filtered set.
  - For those filters Chilpa keeps a copy of the collection on disk, up to 20,000 rows, and reads it again when the collection changes.
  - A double click on a track plays the whole list shown, filtered or not.
  - The first row no longer sits against the controls (#74).
  - A collection keeps its place as more rows arrive (#73) and while the plugin's library syncs: the rows shown stay, paging waits while the source moves, and the header offers Reload when the collection changed (#72).

## Media servers

  - koel signs in with its API key. When a server cannot name a key's owner, the user typed beside the key is the account; that field now shows, optional, in API-key mode (#79).
  - More Subsonic servers sign in and sync: Airsonic-Advanced and other servers that speak an older API version, servers without a scan status such as koel, and accounts that take no token, such as Supysonic and LDAP accounts. A record removed while a sync reads it is skipped, and playlist owners match whatever their case (#79).
  - A password sent as it is, to a server that takes no token, goes only over https or to an address on the local network. On Linux it also goes only on networks the server was signed in from: Send the password only on this network, on by default for each server, with Forget other networks beside it. Signing in over plain http asks first, and a server that took a token and now refuses it is flagged as one that may be another machine posing as yours. On macOS and Windows the switch is hidden and only the first rule applies (#79).
  - Turning API key on or off clears the secret field, so a password typed before never goes out as a key (#79).
  - A DLNA listing with tags that are not UTF-8, or with characters XML does not allow, no longer drops its page and the rest of its folder, and a sync by Search no longer falls back to walking the whole library (#66).
  - DSF and DSDIFF originals on a DLNA server are synced, MiniDLNA's audio/x-dsd included. A DSD track from a media server plays through the same DoP, native or PCM path as a local file, and its offline copy keeps its format (#68).
  - A track a server lists without tags is filed under the folders that hold it, and a DSD file's own tag and cover are read from the server.
  - A server that refuses a range past the end of a file no longer fails the end of every track, and a file shorter than the first read opens.

## Casting

  - A DLNA renderer plays a track from a DLNA server straight from the server, and this computer only drives it. A server or renderer that cannot do this keeps the relay (#67).
  - Tracks from a server that answers a request for the first byte with the whole file, such as MiniDLNA, cast (#70).
  - When a Cast receiver fails without ever reaching this computer, Chilpa says so and names the port to allow, instead of saying the receiver does not support the format (#75).
  - A DLNA renderer gets the track's duration, and one that still reports the previous track's length no longer ends a track a few seconds in.

## Listening and scrobbling

  - What plays on a cast receiver counts in Listening Stats and goes to Last.fm, ListenBrainz and the media server's play count. A track moved between this computer and a receiver while it plays is one listen (#47).
  - Turning Last.fm or ListenBrainz on no longer snaps back off. A listen heard while the account connects is sent once it is allowed, and the track still playing goes out as now playing (#47).
  - A stream whose length the decoder does not know takes the length its source gives, so it can be scrobbled (#47).

## Devices

  - On macOS, a player whose card is formatted exFAT gets a device profile and syncs; creating the profile failed with "Operation not supported (os error 45)". What Chilpa copies there leaves none of the ._ files macOS writes beside each file on such a card.
  - On macOS, Device reads accented names on a FAT or exFAT card in the form the card stores them: music under an accented folder spelled in another case is not copied a second time, and playlists name those tracks as the card holds them. A file another system named in decomposed form, which macOS lists but cannot open, no longer stops the sync; when Chilpa placed it there, the review stops and names it instead of copying it a second time.
  - Device ignores the ._ files, .DS_Store and the .fseventsd, .Spotlight-V100, .Trashes and .TemporaryItems folders a Mac leaves on a card, instead of listing them as music from elsewhere.
  - Several albums sent from Library get a card each, in their order, with their covers.
  - A selected track whose file is not at hand stays off the player for that sync; the rest goes on, and the review names what was left out.
  - Tracks inside an SACD image go to the player as DSF files, tagged with the Library's title, album artist and track number. Nothing is written on this computer.
  - When the player cuts a sync off, Device lists the files already copied as this computer's.

## Playback

  - A track whose source was still busy when it was opened ahead is opened again at its turn instead of being passed over.
  - With the output lock on, a play no longer stays on an output that is gone.
  - Settings > Audio > Diagnose responds again (#75).

## Library and navigation

  - The album header is compact. Genres, the label and tags sit in one row of small chips, with Tag at the end to add one; the length and the quality share a line; search sits in the row of buttons, or on a line of its own when the window is narrow. A record's description shows two lines, with Read more after them when there is more.
  - The Info line under the album header is gone. What it said that mattered, a record that cannot play now or one still being read, shows in the header.
  - Pages have the same margin on the sides and on top.
  - Back returns to the place left in Library, Artists, Folders, Settings, the playlist manager, offline music and the other lists. A new visit to a page starts at the top (#78).
  - An artist's Albums and Appears On shelves follow their order, direction and search. They offer Date added, Alphabetical, Artist, Label, Genre, Release date and Duration, grouped by letter, artist, year or decade, and Release date uses the full date when the tracks carry it (#65).
  - Shelves and source listings offer only the orders that change something (#65).
  - No thin row of raw cover under the album header.
  - Filter tags in Tracks sit on whole pixels, so their text stays sharp at scale 1.

## Plugins and integrations

  - The sidebar opens a plugin's Discover with the genres it was left with, and that is the page prepared at startup (#29).
  - Search asks only the sources that can search, so "Unknown importer method" no longer shows under the results (#77).
  - A plugin folder that allows it offers Delete folder… in the sidebar. The plugin decides, and a refusal shows in the dialog.
  - A plugin removed and installed again starts without its old Discover genres and collection filters.
  - A plugin's track that reaches the player as plain PCM is named by the codec its source declares, so the track and its album page agree instead of the track reading WAV, on a cast receiver too (#82).
  - About credits eliappo for the NixOS plugin sandbox, and neurochaotic and olivierlemoal for their code in this release.

## Translations

  - Traditional Chinese, updated (#80). Its question for deleting a server playlist now puts the playlist and the server in their places.

Subsonic servers other than Navidrome, cast receivers, DSD from media servers and SACD images on portable players still need testing on each listener's own setup. Open an issue for anything that breaks.
