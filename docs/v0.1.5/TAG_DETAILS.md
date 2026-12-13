# 0.1.5

155 changes since 0.1.4, 109 of them fixes. Plugin collections now read as lists you can filter by column, Chilpa signs in to many more Subsonic servers without handing a password to the wrong network, and DSD plays from media servers the way it plays from disk.

## Highlights

  - Plugin collections as lists. A collection shows as a list or a grid, and a list filters by its column names as Tracks does, over a copy of up to 20,000 rows kept on disk. A double click plays the whole list shown, and the list keeps its place while rows arrive and while the plugin's library syncs (#72, #73, #74).
  - More Subsonic servers. koel signs in with its API key, Airsonic-Advanced and other older servers are asked in their own API version, and accounts that take no token, such as Supysonic and LDAP ones, sign in with the password itself (#79). That password goes only over https or to a local address, and on Linux only on the networks the server was signed in from.
  - DSD from media servers. DSF and DSDIFF originals on a DLNA server are synced and play through the same DoP, native or PCM path as a local file. Tracks the server lists without tags are filed by their own tag or their folders, and a listing with tags that are not UTF-8 no longer loses part of a folder (#66, #68).
  - Casting. A DLNA renderer fetches a DLNA server's track from the server itself (#67), tracks from MiniDLNA cast (#70), and when a Cast receiver cannot reach this computer, Chilpa says so and names the port to allow (#75).
  - Listens from cast receivers. What plays on a receiver counts in Listening Stats and goes to Last.fm, ListenBrainz and the media server, and turning Last.fm or ListenBrainz on no longer snaps back off (#47).
  - Back goes back. Library, Artists and the other lists return to the place left, and a new visit starts at the top (#78). An artist's shelves sort by every order their records carry (#65).
  - A compact album header. Genres, label and tags sit in one row of small chips, the Info line is gone, and pages share one margin on every side.
  - Portable players. On macOS, a player whose card is formatted exFAT gets a profile and syncs. Tracks inside an SACD image go to the player as DSF files, and a track with no file at hand no longer stops a sync.

Thank you to everyone who opened issues: @Rollbacke (#29), @finnvyrn (#47), @nicolas-r (#65), @szflo (#66, #67, #68, #70), @olivierlemoal (#72), @FossKay (#74), @kmcd39 (#75), @am4c130d (#78), @LucasLaprad (#79) and @Thorazin (#82). And to @olivierlemoal, who kept a collection's place as its rows arrive (#73), @neurochaotic, who kept search from asking sources that cannot search (#77), and @bruce-awareit, who updated the Traditional Chinese translation (#80).
