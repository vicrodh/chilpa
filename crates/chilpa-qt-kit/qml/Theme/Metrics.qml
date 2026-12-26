pragma Singleton
import QtQuick

// Every measure the window uses, in logical pixels (design/01-tokens.md,
// 02-layout.md and 03-components.md). Nothing outside Theme/ writes a size by
// hand; the QML literal check fails if it does.
QtObject {
    readonly property int discoveryEntryWidth: 300
    readonly property int discoveryEntryHeight: 88
    readonly property int discoveryLogoWidth: 72
    readonly property int labelPageLogo: 240
    readonly property int discoveryGenreHeight: 220
    readonly property int discoveryHeroHeight: 300
    readonly property int albumGenresHeight: 600
    readonly property int metadataChangeHeight: 112
    readonly property int metadataChangeInvalid: 36
    readonly property int metadataPreviewRows: 3
    readonly property int discoveryTableCountWidth: 76
    readonly property int discoveryTableCountsMin: 620
    readonly property real discoveryTableTitleRatio: 0.6
    readonly property int discoveryPageSize: 60
    readonly property int discoveryPreview: 8
    readonly property int discoverySearchChars: 256
    readonly property int discoveryTrackNarrow: 920
    readonly property int outputDetailsWidth: 700
    // The track information modal: room for three columns of facts, each no
    // narrower than a cell; a narrower window takes fewer columns.
    readonly property int trackInfoWidth: 680
    readonly property int trackInfoHeight: 620
    readonly property int trackInfoCell: 150
    readonly property int outputDetailsHeight: 520
    readonly property int outputDetailsChrome: 240
    // The window.
    readonly property int windowWidth: 1280
    readonly property int windowHeight: 800
    readonly property int windowMinWidth: 960
    readonly property int windowMinHeight: 600
    readonly property int displayMinWidth: 340
    readonly property int displayMinHeight: 320
    // The strip along the edges where dragging resizes a frameless window.
    readonly property int windowGrip: 6

    // Spacing.
    // The window's margin on its four sides: 6, which covers the rounded
    // corners of a macOS window.
    readonly property int spaceWindow: 6
    // A page's margin, the same on its sides and on top.
    readonly property int contentX: 22
    readonly property int contentTop: contentX
    readonly property int contentBottom: 120
    readonly property int gridGap: 20
    readonly property int section: 30
    readonly property int hitMin: 24
    readonly property int gap2: 2
    readonly property int gap4: 4
    readonly property int gap6: 6
    readonly property int gap8: 8
    readonly property int gap10: 10
    readonly property int gap12: 12
    readonly property int gap14: 14
    readonly property int gap16: 16
    readonly property int gap20: 20
    readonly property int modalInset: 20
    readonly property int modalInsets: 40
    readonly property real modalMaxHeightRatio: 0.8
    readonly property int gap22: 22
    readonly property int gap24: 24

    // The artist scene's v2.1.2 geometry, kept together so its virtual row
    // positions and the card layout stay in step.
    readonly property int sceneCardWidth: 200
    readonly property int sceneCardHeight: 246
    readonly property int sceneCardGap: 24
    readonly property int sceneRowGap: 11
    readonly property int sceneGroupHeader: 44
    readonly property int sceneHeroFlag: 140
    readonly property int sceneHeroHeight: 160
    readonly property int sceneCompactFlag: 28
    readonly property int sceneCompactHeight: 45
    readonly property int sceneNavHeight: 48
    readonly property int sceneNavButton: 36
    readonly property int sceneGenreBadge: 16
    readonly property int scenePadLeft: 18
    readonly property int scenePadTotal: 26
    readonly property int sceneFooterHeight: 100
    readonly property int sceneSearchWidth: 200
    readonly property int sceneProgressWidth: 250
    readonly property int sceneProgressHeight: 4
    readonly property int sceneProgressFull: 100
    readonly property int sceneLoadingDisc: 96
    readonly property int sceneLoadingIcon: 42
    readonly property int sceneWaitWidth: 320
    readonly property int sceneTimeoutWidth: 360
    readonly property int sceneErrorWidth: 500
    readonly property int sceneErrorInset: 64
    readonly property int sceneNoResultY: 190
    readonly property int sceneRailCell: 15
    readonly property int sceneGenreWidth: 530
    readonly property int sceneGenreInset: 40
    readonly property int sceneGenreMaxHeight: 440
    readonly property int sceneGenreListHeight: 280
    readonly property int sceneGenreChoiceHeight: 36
    readonly property int sceneGenreColumns: 3
    readonly property int sceneGenreRadio: 14
    readonly property int sceneGenreDot: 6
    readonly property real sceneCircleRadius: 0.5
    readonly property int sceneFilterHeader: 52
    readonly property int sceneFilterSearch: 41
    readonly property int sceneFilterFooter: 57
    readonly property int sceneFilterPad: 12
    readonly property int sceneFilterGap: 6
    readonly property int sceneFilterSides: 2
    readonly property int sceneFilterEmpty: 48
    readonly property int scenePanelRailWidth: 240
    readonly property int scenePanelRow: 64
    readonly property int scenePanelGroupHeader: 32
    readonly property int scenePanelPortrait: 48
    readonly property int scenePanelGridGap: 22
    readonly property int scenePanelSectionHeader: 51
    readonly property int scenePanelPadLeft: 24
    readonly property int scenePanelPadTotal: 40
    readonly property int sceneJumpDuration: 250

    // The dynamic background (01-tokens 1.6, as QBZ draws it): the dark veil
    // over the field, and the light theme's veil, a notch stronger.
    readonly property real ambientDim: 0.35
    readonly property real ambientVeilLight: 0.55 // derived: min(0.72, ambientDim + 0.2)
    // The wallpaper mode's blur, in MultiEffect's pixels at blur 1.0, and
    // how far a compositor's rectangle may differ from the window's size
    // and still be it.
    readonly property int wallpaperBlurMax: 64
    readonly property int wallpaperWindowTolerance: 64

    // Radii.
    readonly property int radiusPanel: 12
    readonly property int radiusPlayer: 14
    readonly property int radiusMenu: 10
    readonly property int radiusLcd: 9
    readonly property int radiusCard: 8
    readonly property int radiusControl: 7
    readonly property int radiusItem: 6
    readonly property int radiusArtSmall: 5
    readonly property int radiusRow: 4

    // Icons: glyph sizes.
    readonly property int iconXs: 11
    readonly property int iconSm: 13
    readonly property int iconMd: 15
    readonly property int iconNav: 17
    readonly property int iconSkip: 19
    readonly property int iconPlay: 28

    // Controls.
    readonly property int button24: 24
    readonly property int button26: 26
    readonly property int button28: 28
    readonly property int button30: 30
    readonly property int button32: 32
    readonly property int button40: 40
    readonly property int queueViewportAction: 22
    readonly property int queueActionRail: queueViewportAction + gap8
    readonly property int queueActionInset: contentX - gap8
    readonly property int queueScrollGutter: queueActionInset - scrollbarWidth / 2
    readonly property int queueSearchMin: 120
    readonly property int chipHeight: 24
    readonly property int chipCompact: 22
    readonly property int pillHeight: 30
    readonly property int pillPadding: 14
    readonly property int segmentWidth: 30
    readonly property int segmentHeight: 24
    // A segment's count chip (QBZ's tab bar): its height, its least
    // width, the room around its number and the gap after the label.
    readonly property int countChip: 16
    readonly property int countChipMin: 18
    readonly property int countChipPadding: 5
    readonly property int countChipGap: 7
    readonly property int fieldHeight: 28
    readonly property int fieldPadding: 9
    readonly property int fieldHeightLarge: 32
    readonly property int selectWidth: 260
    readonly property int albumVersionMenuWidth: 560
    readonly property int castMenuWidth: 270
    // The optional processing editor.
    readonly property int dspPanelWidth: 1200
    readonly property int dspPanelHeight: 840
    readonly property real dspPanelHeightRatio: 0.92
    readonly property int dspSidebarWidth: 224
    readonly property int dspSidebarThreshold: 880
    readonly property int dspNavigationHeight: 44
    readonly property int dspPresetRowHeight: 76
    readonly property int dspFilterRowHeight: 48
    readonly property int dspFilterMinWidth: 760
    readonly property int dspBandIndexWidth: 32
    readonly property int dspAdvancedFilterRowHeight: 112
    readonly property int dspSectionGap: 32
    readonly property int dspKnobSize: 112
    readonly property int dspKnobIndicator: 20
    readonly property int dspCurveHitRadius: 16
    readonly property int dspChannelWidth: 110
    readonly property int dspPreviewInterval: 50
    readonly property int dspSearchInterval: 200
    readonly property real dspCurveAspectRatio: 0.32
    readonly property real dspCurveHeightShare: 0.42
    readonly property int dspCompactWidth: 520
    readonly property int dspSliderHeight: 180
    readonly property int dspSliderWidth: 36
    readonly property int dspGraphicBandMinWidth: 48
    readonly property int dspSliderHandle: 16
    readonly property int dspCurveHeight: 220
    readonly property int dspBandShapeWidth: 176
    readonly property int dspBandValueWidth: 86
    readonly property int dspImportHeight: 180
    readonly property int menuWidth: 236
    readonly property int menuMaxWidth: 310
    readonly property int trackFilterWidth: 320
    readonly property int trackFilterHeight: 440
    readonly property real trackFilterHeightShare: 0.4
    // Each standalone track list keeps this fraction of a viewport on each side.
    readonly property real trackScrollCacheShare: 0.25
    readonly property int trackFilterShortHeight: 200
    readonly property int trackSkeletonMaxRows: 64
    readonly property int trackFilterTagWidth: 240
    readonly property int menuIconColumn: 18
    readonly property int menuItem: 30
    readonly property int menuItemTall: 44
    // The least a rich option of a select stands: its source, its name and
    // the line under it, wrapped whole.
    readonly property int menuItemRich: 48
    // The date picker: its month of days, and each day.
    readonly property int datePickerWide: 252
    readonly property int datePickerDay: 32
    readonly property int toggleWidth: 38
    readonly property int toggleHeight: 22
    readonly property int toggleKnob: 16
    readonly property int toggleInset: 3
    readonly property int toggleCompactWidth: 32
    readonly property int toggleCompactHeight: 18
    readonly property int toggleCompactKnob: 14
    readonly property int toggleCompactInset: 2
    readonly property int focusRing: 2
    // How far outside a slider its focus ring sits (QBZ's QbzSlider).
    readonly property int focusRingGap: 3
    // The role of a settings row's key in its model (Qt.UserRole + 1).
    readonly property int settingsKeyRole: 257
    // How many times a search's row is looked for before giving up.
    readonly property int settingsSeekTries: 10
    readonly property int tooltipDelay: 600
    // How long the pointer rests before the line under it is looked at,
    // to say itself whole if it was cut short (CutTextTips).
    readonly property int cutTextLook: 150
    readonly property int toastMinWidth: 280
    readonly property int toastMaxWidth: 560
    readonly property int toastBottom: 88
    readonly property int toastWithSelectionBottom: 140
    // Above every popup of the overlay.
    readonly property int tooltipLayer: 1000
    // How long a screenshot waits for covers and fonts to arrive.
    readonly property int shotDelay: 2500
    // The longest a scripted scroll test runs.
    readonly property int scrollTestSeconds: 15
    // 60% of the 10 it had: the bar sits beside the content, not over it.
    readonly property int scrollbarWidth: 6
    // Where a page's scrollbar sits: the middle of the margin to the right
    // of its content, off the rows and the cards (ArtistPage keeps its bar
    // in that margin too).
    readonly property real pageGutter: contentX / 2 // derived: the middle of a page's margin
    readonly property int scrollbarThumbMin: 64

    // Sidebar (02-layout.md 2).
    readonly property int sidebarWidth: 212
    readonly property int sidebarCollapsed: 56
    readonly property int sidebarSnapCollapsed: 150
    readonly property int sidebarSnapClosed: 28
    readonly property real sidebarMaxShare: 0.40
    readonly property int sidebarPadV: 12
    readonly property int sidebarPadH: 10
    readonly property int sidebarGap: 14
    readonly property int navItemHeight: 30
    readonly property int navItemPadding: 9
    readonly property int navSubIndent: 31
    readonly property int playlistRowHeight: 28
    readonly property int resizeHandle: 9
    readonly property int notchLong: 30
    readonly property int notchShort: 3
    readonly property real notchSoft: 0.35
    readonly property real notchStrong: 0.6

    // Tab bar (02-layout.md 3).
    readonly property int tabBarHeight: 42
    readonly property int tabBarTop: 6
    readonly property int tabHeight: 28
    // What a wheel reports for one notch.
    readonly property int wheelNotch: 120
    readonly property int tabMaxWidth: 180
    readonly property int tabPadLeft: 11
    readonly property int tabPadRight: 11
    readonly property int tabClose: 18
    // The narrowest a tab's name field gets while it is renamed.
    readonly property int tabRenameMin: 96
    readonly property int windowControl: 24
    // What a Mac's three controls take at the window's left, at the least.
    readonly property int windowControlsRoom: 78
    // How many times their placing is asked before giving up.
    readonly property int systemControlsTries: 25
    readonly property int dividerHeight: 18
    readonly property int hairline: 1

    // Player bar (02-layout.md 7).
    readonly property int playerHeight: 70
    // Standing tall with the waveform: half as much again, upward.
    readonly property int playerHeightTall: 105
    // How tall the bar stands now: the bar writes it, and whatever must stay
    // clear of it reads it here instead of asking the bar.
    property int playerSpace: playerHeight
    readonly property int floatingPlayerClearance: playerSpace > 0 ? playerSpace + spaceWindow : 0
    // Where the window's planes (the sidebar, the content, the right panel)
    // start and how far above the window's bottom they end: the player's
    // layout writes them, under the tab bar and the window's margin unless a
    // full-width player takes that room.
    property int shellTop: tabBarHeight
    property int shellBottom: spaceWindow
    readonly property int playerBottom: spaceWindow
    // The same margin as the sidebars'.
    // How long the mouse is still before the bar steps away, when asked to.
    readonly property int playerIdle: 10000
    readonly property int playerPadLeft: 14
    readonly property int playerPadRight: 12
    // Tall enough for the seek bar to stay clear of who plays and the record.
    readonly property int lcdHeight: 54
    // The band the waveform takes above the rest when the bar stands tall.
    readonly property int waveformBand: 35
    readonly property int lcdArt: 44
    // The ring that stands in for Play while a track is on its way (QBZ's
    // TransportControls.qml): the button less 8, drawn 2 wide.
    readonly property int loadingRingInset: 8
    readonly property int loadingRingStroke: 2
    // The player bar's cover, grown on hover: 400 first, 250 since 2026-10-10.
    readonly property int artPreview: 250
    readonly property int artPreviewFrame: 6
    // A cover shown whole takes its own proportion inside this share of the
    // window (QBZ's lightbox).
    readonly property real lightboxShare: 0.9
    readonly property int progress: 2
    readonly property int progressHover: 4
    readonly property int seekKnob: 10
    readonly property int seekHit: 10
    readonly property int volumeWidth: 64
    readonly property int volumeTrack: 3
    readonly property int volumePopupWidth: 52
    readonly property int volumeVerticalLength: 92
    readonly property int playerNoTimes: 480
    // What the wheel moves the volume by.
    readonly property int volumeStep: 5
    readonly property int playerNoVolume: 660
    // What the song's card keeps beside the button for the details; with
    // less than this the bar goes without that button.
    readonly property int playerCardMin: 240
    readonly property int qualityTooltipWidth: 320
    readonly property int qualityTooltipLabel: 68
    readonly property int shadowElevatedY: 12
    readonly property int shadowElevatedBlur: 32
    readonly property int shadowKeyY: 1
    readonly property int shadowKeyBlur: 3
    readonly property int shadowSubtleY: 1
    readonly property int shadowSubtleBlur: 2

    // Track rows (03-components.md TrackRow).
    readonly property int rowCompact: 24
    readonly property int rowRich: 56
    readonly property int rowHeader: 24
    readonly property int rowGroup: 34
    readonly property int rowWork: 40
    // A header that stands for a record among several: its cover and
    // three lines beside it.
    readonly property int rowRecord: 72
    readonly property int artRecord: 56
    // The cover a disc's divider carries when its box gives each its own.
    readonly property int artGroup: 28
    // A plugin collection's list rows, as QBZ's Library lists draw them.
    readonly property int rowFeed: 50 // QBZ views/library/FeedListRow.qml:31
    readonly property int rowRelease: 64 // QBZ views/AlbumListRow.qml:91
    readonly property int rowPlaylist: 60 // QBZ views/PlaylistListRow.qml:52
    readonly property int artFeed: 36 // QBZ views/library/FeedListRow.qml:163
    readonly property int artRelease: 44 // QBZ views/AlbumListRow.qml:242, views/PlaylistListRow.qml:116
    readonly property int colKind: 116 // QBZ views/library/FeedListRow.qml:329
    readonly property int colQualityWide: 150 // QBZ views/library/FeedListRow.qml:396, views/AlbumListRow.qml:82
    readonly property int colLabel: 150 // QBZ views/AlbumListRow.qml:81
    readonly property int colYear: 64 // QBZ views/AlbumListRow.qml:83
    readonly property int feedHeart: 18 // QBZ views/library/FeedListRow.qml:423
    readonly property real kindTracking: 1.2 // QBZ views/library/FeedListRow.qml:354
    // The Home's compact grid, as QBZ's (SlimCarousel and TrackSlimRow):
    // rows of a small cover and two lines, four across and three down, a
    // page of twelve, two pages at most.
    readonly property int slimRow: 60
    readonly property int slimArt: 44
    readonly property int slimColumns: 4
    readonly property int slimRows: 3
    readonly property int slimPages: 2
    // The Offline music page, as QBZ's offline cache (OfflineManagerView):
    // a record's row, a track's, the artists' rail, and the usage bar.
    readonly property int offlineRecordRow: 60
    readonly property int offlineTrackRow: 44
    readonly property int offlineRail: 210
    readonly property int offlineUsageBar: 8
    // A track's offline state around its menu button, and the line of a
    // selection's progress drawn over its page's header rule.
    readonly property int offlineRing: 20
    readonly property int offlineRingStroke: 2
    readonly property int offlineLine: 2
    // The results page, as QBZ's (SearchView): a rail of thirty at most, six
    // songs on All and six more at a time, and twenty more at a time on a tab
    // of its own. Records page up to three rows at a time.
    readonly property int searchRail: 30
    readonly property int searchSongs: 6
    readonly property int searchPage: 20
    readonly property int searchRecordRows: 3
    readonly property int rowPadCompact: 10
    readonly property int rowPadRich: 8
    readonly property int colGrip: 18
    readonly property int colIndexCompact: 26
    readonly property int colIndexRich: 32
    readonly property int colArt: 52
    readonly property int artRow: 40
    readonly property int colSource: 56
    readonly property int colQualityCompact: 96
    readonly property int colQualityRich: 118
    readonly property int colRating: 82
    // A name a list can be asked to show: a composer, a genre, a label.
    readonly property int colName: 128
    // The favorite's heart and the button that opens the row's menu.
    // The heart and the menu button, a cell each.
    readonly property int rowAction: 28
    readonly property int colMore: rowAction * 2 // derived: two cells

    // The data view keeps technical values readable and scrolls sideways.
    readonly property int nerdyTableWidth: 1680
    readonly property int nerdyFormat: 76
    readonly property int nerdyCodec: 88
    readonly property int nerdyRate: 128
    readonly property int nerdyDepth: 64
    readonly property int nerdyChannels: 88
    readonly property int nerdySize: 96
    readonly property int nerdyYear: 64
    readonly property int nerdySource: 110
    readonly property int nerdyArtwork: 80
    // The arrows that move a row: stacked in a rich row, side by side in a
    // compact one.
    readonly property int moveCell: 18
    readonly property int moveCellCompact: 15
    readonly property int colMoveRich: 22
    readonly property int colMoveCompact: moveCellCompact * 2 // derived: two cells
    readonly property int colPlaysCompact: 60
    readonly property int colPlaysRich: 92
    readonly property int colFavorite: 32
    readonly property int colTimeCompact: 44
    readonly property int colTimeRich: 48
    readonly property int playingBarWidth: 2
    readonly property int playingBox: 12
    // The playing row's edge mark, as QBZ draws it: 3 px, 2 in from the
    // row's start and 7 short of its top and bottom.
    readonly property int playingEdge: 3
    readonly property int playingEdgeInset: 7
    // The moving bars: four of 3 px every 5 px in an 18 by 14 box, on an
    // 800 ms loop.
    readonly property int eqWide: 18
    readonly property int eqTall: 14
    readonly property int eqBar: 3
    readonly property int eqStep: 5
    readonly property int eqLoop: 800
    // Enough to build every row of a list that grows instead of scrolling.
    readonly property int fitContentBuffer: 100000

    // Album cards and grids (02-layout.md 4, 03-components.md AlbumCard).
    readonly property int cardMinWidth: 180
    readonly property int albumCardWidth: 200
    readonly property int gridMinColumns: 3
    readonly property int cardTextGap: 8
    readonly property int cardTextHeight: 40
    readonly property int overlayPad: 8
    readonly property int overlayCheck: 24
    readonly property int overlayPlay: 40
    readonly property int overlayButton: 30
    readonly property int overlayIcon: 16
    readonly property int overlayCheckIcon: 19
    readonly property int cardRing: 2
    readonly property int carouselCard: 164
    readonly property int ratingStar: 14
    readonly property int ratingMaximum: 5
    // The quick view under a row (03-components.md AlbumQuickView).
    readonly property int quickArt: 184
    readonly property int quickPad: 22
    readonly property int quickPadBottom: 18
    readonly property int quickGap: 28
    readonly property int quickNotch: 12
    readonly property int selectionBarHeight: 44
    readonly property int selectionBottom: 88
    // Covers are decoded at sizes rounded up to this step, in device pixels.
    readonly property int artDecodeStep: 128

    // Headers of screens.
    readonly property int shelfHeader: 40
    // How many records a home shelf reads: more than one row can show at
    // any width, so a wider window never shows a gap.
    readonly property int shelfLimit: 12
    // How many items a source's shelf shows before a size is chosen.
    readonly property int shelfItems: 18
    readonly property int shelfTrackLimit: 6
    readonly property int mostPlayedLimit: 10
    readonly property int heroArt: 220
    readonly property int pageHero: 168
    readonly property int playlistFilter: 26
    readonly property int playlistIndent: 22
    readonly property int heroGap: 28
    readonly property int barHeight: 44

    // Library (02-layout.md 9).
    readonly property int breadcrumb: 32
    readonly property int panesHeight: 212
    readonly property int panesMin: 102
    readonly property int panesMax: 420
    readonly property int paneHeader: 28
    readonly property int paneRow: 22
    readonly property int panesHandle: 12
    readonly property int toolbar: 28
    readonly property int crumbHeight: 22

    // The search flyout (design/02 8, design/03 SearchFlyout).
    readonly property int searchFlyout: 680
    // The player's options (the player bar's switches).
    readonly property int playbackOptionsWidth: 320
    readonly property int optionRow: 44
    readonly property real disabledOpacity: 0.45
    readonly property int searchTop: 14
    readonly property int searchHeader: 26
    readonly property int searchRow: 46
    readonly property int searchArt: 36
    readonly property int searchBest: 68
    readonly property int searchAvatar: 52
    // The filter field of a screen that searches itself (design/04 11).
    readonly property int screenSearch: 200
    readonly property int sourcesPopoverWidth: 640
    readonly property int sourceFilterRow: 44
    // Sources in the Library's crumb line: the popover and its rows.
    readonly property int sourcesScopeWidth: 300
    readonly property int sourcesScopeChevron: 12
    readonly property int sourcesScopeRule: 16
    readonly property int playlistModalWidth: 420
    readonly property int linkModal: 520
    readonly property int playlistModalHeight: 520
    readonly property int playlistPickerRow: 58
    // The add-to-playlist picker, as QBZ's: its card, the column of the
    // playlists that already hold the tracks, a row of its list, the list's
    // tallest and how many playlists it shows before saying how many more.
    readonly property int playlistPickerWidth: 735
    readonly property int playlistPickerHeight: 560
    readonly property int playlistAlreadyIn: 221
    readonly property int playlistChoiceRow: 41
    readonly property int playlistChoiceList: 322
    readonly property int playlistChoiceRows: 8
    readonly property int playlistManagerSearch: 250
    readonly property int playlistManagerListRow: 58
    readonly property int playlistManagerBack: 110
    readonly property int playlistFolderDialog: 360
    readonly property int colorSwatch: 28
    readonly property int colorSwatchRadius: 14
    readonly property int playlistCollage: 20
    // Two, so the tiles are whole pixels.
    readonly property int playlistCollageSeam: 2
    readonly property int contentHorizontalMargins: contentX * 2 // derived: a page's margin on both sides
    readonly property int selectionHorizontalPadding: 32

    // The right panel (design/02 5).
    readonly property int rightPanel: 300
    readonly property int panelHeader: 40
    // A share kept as a whole number, in thousandths.
    readonly property int shareUnits: 1000
    readonly property int listenArt: 232
    readonly property int listenWide: 900
    readonly property int queueMin: 250
    readonly property int lyricsMin: 110
    readonly property int detailsMin: 200
    // A label's logo in the details: three wide by two high.
    readonly property int detailsLogo: 48
    // The lyrics' options: the flyout under the panel's header and the
    // field its language is chosen in.
    readonly property int lyricsOptions: 288
    readonly property int lyricsLanguage: 148
    readonly property int queueRow: 46
    readonly property int queueNowRow: 48
    readonly property int queueArt: 36
    readonly property int queueGrip: 12
    readonly property int queueMore: 20
    // "Now playing" and "Up next" over their rows.
    readonly property int queueSection: 26

    // Settings (design/03 SettingsRow, design/06 Settings).
    readonly property int settingsNav: 188
    readonly property int settingsRow: 54
    readonly property int settingsGroup: 44
    readonly property int settingsMaxWidth: 880
    readonly property int articleWidth: 760
    readonly property int analysisInventoryWidth: 900
    readonly property int analysisInventoryHeight: 720
    // The percentage beside a settings slider.
    readonly property int settingsPercent: 40
    // The sheet of keyboard shortcuts and its editor at their widest, the
    // room they leave around themselves, and the sleep timer's popover.
    readonly property int shortcutsSheet: 980
    readonly property int shortcutsEditor: 1080
    readonly property int shortcutsAround: 80
    readonly property int sleepTimer: 220
    readonly property int folderRow: 48
    readonly property int folderDateWidth: 130
    readonly property int folderStatusWidth: 70
    readonly property int folderPolicyWidth: 188
    readonly property int folderEntry: 44
    readonly property int folderArt: 34
    readonly property int folderTreeWidth: 272
    readonly property int folderTreeMin: 136
    readonly property real folderTreeShare: 0.5
    readonly property int folderTreeRow: 26
    readonly property int folderTreeIndent: 16
    readonly property int folderTileMinWidth: 180
    readonly property int folderCardMin: 140
    readonly property int folderCardText: 42
    readonly property int folderListRow: 34
    readonly property int folderGlyph: 32

    // The strip of letters beside a grouped list.
    readonly property int alphaStrip: 18
    readonly property int alphaCell: 15
    readonly property int folderTileHeight: 72
    readonly property int folderAlbumRow: 54
    // How the columns share the width, by column; the ones shown split it.
    readonly property var paneShare: ({ year: 0.7, genre: 1.0, label: 1.0, composer: 1.1, rating: 0.9, bits: 0.8, rate: 1.0, tag: 1.0, artist: 1.2, album: 1.3 })

    // The metadata editor: a spreadsheet of tracks and the record's column.
    readonly property int metadataCover: 96
    readonly property int metadataCandidate: 72
    readonly property int metadataRow: 32
    readonly property int metadataHit: 40
    readonly property int metadataDisc: 56
    // The column that marks a track's work, and the mark in it.
    readonly property int metadataWork: 36
    readonly property int metadataWorkMark: 20
    readonly property int metadataTrack: 64
    readonly property int metadataTitleMin: 180
    readonly property int metadataCellMin: 150
    readonly property int metadataCellPad: 9
    readonly property int metadataDetailsBar: 38
    readonly property int metadataDetails: 270
    readonly property int metadataHitsShown: 5
    readonly property int metadataColumnMin: 340
    readonly property int confirmWidth: 440
    // The add-a-server wizard: as wide as the HiFi Wizard's card, and as
    // tall as its longest step needs before it scrolls.
    readonly property int serverWizardWidth: 620
    readonly property int serverWizardHeight: 600

    // The artist page (ui/design: artist). The portrait, the one card of
    // the latest release, the Network sidebar and its rows, the jump bar,
    // and how much is shown before "Load more".
    readonly property int artistPortrait: 200
    // The picture behind a person's page: how far down it reaches, and the
    // width it is decoded at.
    readonly property int backdropHeight: 420
    readonly property int backdropDecode: 1280
    readonly property int networkPanel: 300
    readonly property int networkPad: 14
    readonly property int networkRow: 28
    readonly property int networkTab: 44
    readonly property int networkPreview: 12
    readonly property int networkNarrow: 1366
    readonly property int jumpBar: 44
    readonly property int jumpOffset: 48
    readonly property int bioChars: 360
    readonly property int previewRows: 5
    readonly property int blockGap: 32
    readonly property int networkValue: 150
    readonly property int storyArt: 72
    // I keep the device screen's bounded tables and wrapping controls in the shared theme.
    readonly property int deviceSelectWidth: 280
    readonly property int deviceRowHeight: 52
    readonly property int deviceSizeWidth: 84
    readonly property int deviceTableHeader: 32
    readonly property int deviceDetailHeight: 96
    readonly property int deviceNoticeHeight: 104
    readonly property int deviceGalleryHeight: 260
    // The device screen's drawing, cards, columns and space bar (devices canvas, 2026-11-30).
    readonly property int deviceArtWidth: 120
    readonly property int deviceArtHeight: 168
    readonly property int deviceArtCompactWidth: 90
    readonly property int deviceArtCompactHeight: 126
    readonly property int deviceTileWidth: 132
    readonly property int deviceTileText: 58
    readonly property int deviceBar: 16
    readonly property int deviceSwatch: 8
    readonly property int deviceListArt: 26
    readonly property int deviceLineHeight: 36
    readonly property int deviceStepMark: 20
    readonly property int deviceActionColumn: 200
    readonly property int deviceOriginColumn: 220
    readonly property int deviceSearchWidth: 220
    readonly property int deviceCapacityWidth: 560
    readonly property int deviceNarrowWidth: 880
    readonly property real deviceTintOpacity: 0.45
    readonly property int visualizerBandTall: 42
    readonly property int statusMessageLines: 6
    readonly property int statusBriefLines: 2
}
