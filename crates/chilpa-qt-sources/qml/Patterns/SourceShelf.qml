import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"

Column {
    id: shelf
    property string modelKind: "source"
    property Flickable viewport: null
    property var section: ({})
    property string selectedTag: ""
    property bool wrap: false
    property bool oneRow: false
    // Only records whose title holds every word of it.
    property string filter: ""
    // No sort, no play and no Load more: the page's folded "Other".
    property bool plain: false
    property bool active: true
    property bool liveUpdates: true
    property int snapshotRevision: Library.remoteRev
    property int snapshotGeneration: 0
    onSectionChanged: { snapshotRevision = Library.remoteRev; snapshotGeneration++ }
    onActiveChanged: if (active) { snapshotRevision = Library.remoteRev; snapshotGeneration++ }
    property int catalogRevision: 0
    property int trackRevision: 0
    Binding { target: shelf; property: "catalogRevision"; when: shelf.active; value: Library.contentRev + (shelf.liveUpdates ? Library.remoteRev : shelf.snapshotRevision) + Library.remoteArtRev; restoreMode: Binding.RestoreNone }
    Binding { target: shelf; property: "trackRevision"; when: shelf.active; value: (shelf.liveUpdates ? Library.remoteRev : shelf.snapshotRevision) + Library.remoteArtRev; restoreMode: Binding.RestoreNone }
    readonly property bool trackSection: section.tracks === true || !!section.tracks_key
    readonly property string activeKey: (section.tags || []).find(t => t.slug === selectedTag)?.key || section.key || ""
    // What the models read by: the shelf's key, or what the document says
    // when the model is the library's (an artist's name).
    readonly property string modelKey: section.model_key || activeKey
    // A source's tracks read in the order and grouping chosen above them.
    readonly property string trackKind: section.tracks || section.tracks_key ? (section.model || "source") : ""
    readonly property string trackListing: section.tracks_key || (section.tracks ? modelKey : "")
    readonly property string trackKey: trackListing && trackKind === "source" ? [trackListing, sorting.sort, oneRow ? "" : sorting.grouped].join("\u001f") : trackListing
    function albumIds() { const ids = []; for (let i = 0; i < cards.albums; i++) ids.push(cards.albumId(i, cards.rev)); return JSON.stringify(ids) }
    spacing: Metrics.gap12
    readonly property bool shown: !!section.error || cards.albums > 0 || tracks.count > 0
    readonly property var loadState: active && trackSection && modelKind === "source" && modelKey ? JSON.parse(Sources.page(modelKey, trackRevision) || "{}") : section
    readonly property bool gridReady: !wrap || oneRow || cards.albums === 0 || grid.implicitHeight >= CardLayout.gridHeight(cards.albums, grid.width, grid.list)
    readonly property bool ready: trackSection ? tracks.ready && (shown || loadState.loading !== true) : cards.ready && gridReady
    // A page of the rail: the cards that fit across, as QBZ's rails step.
    readonly property int viewportColumns: CardLayout.columns(rail.width)
    readonly property real viewportCardWidth: CardLayout.cardWidth
    readonly property int railCards: Math.max(1, Math.min(section.size || (oneRow ? viewportColumns : Metrics.shelfItems), cards.albums))
    // Rows of the rail, which scroll together: a second one only for cards
    // past one view. Its cards follow the first row's, in the model's order.
    property int railRows: 1
    readonly property int railColumns: Math.ceil(railCards / (oneRow || wrap || grid.list || railCards <= viewportColumns ? 1 : Math.max(1, railRows)))
    readonly property int railRowsShown: Math.ceil(railCards / railColumns)
    readonly property real step: viewportColumns * (viewportCardWidth + Metrics.gridGap) // derived: whole library-sized cards and their gaps
    readonly property var horizontalView: trackSection && oneRow ? trackContent.item?.scrollView || null : oneRow ? grid.scrollView : rail
    readonly property real farthest: horizontalView ? Math.max(0, horizontalView.contentWidth - horizontalView.width) : 0
    visible: shown
    AlbumGridModel { id: cards; objectName: "shelfCards"; stableItems: !shelf.liveUpdates; snapshotRev: shelf.snapshotGeneration; kind: shelf.trackSection ? "" : shelf.modelKind; key: shelf.modelKey; limit: shelf.wrap ? 0 : shelf.section.size || Metrics.shelfItems; maxRows: shelf.oneRow ? 1 : 0; columns: grid.columns; order: sorting.sort; group: shelf.oneRow ? "" : sorting.grouped; filter: shelf.filter; contentRev: shelf.catalogRevision }
    TrackListModel { id: tracks; objectName: "shelfTracks"; stableItems: !shelf.liveUpdates; snapshotRev: shelf.snapshotGeneration; kind: shelf.trackKind; key: shelf.trackKey; limit: shelf.section.size || (shelf.oneRow ? shelf.viewportColumns : Metrics.shelfTrackLimit); filterRev: shelf.trackRevision; playingPath: Player.path }
    TrackListModel { id: fullTracks; stableItems: !shelf.liveUpdates; snapshotRev: shelf.snapshotGeneration; kind: tracks.kind; key: tracks.key; filterRev: shelf.trackRevision }
    SectionHeader {
        objectName: "shelfHeader"
        width: parent.width; title: shelf.section.title || ""
        sourceIcon: shelf.section.sourceIcon || ""
        link: shelf.wrap || shelf.modelKind !== "source" || !shelf.section.more || !shelf.section.more_key ? "" : I18n.tr("See all", I18n.rev)
        onLinkClicked: shelf.wrap ? Sources.command("section_more", shelf.activeKey, "") : Navigation.goKey("source", shelf.section.more_key || shelf.section.key)
        paged: !!shelf.horizontalView && shelf.horizontalView.visible && shelf.horizontalView.interactive && shelf.farthest > 0
        canBack: (shelf.horizontalView?.contentX || 0) > 1
        canForward: (shelf.horizontalView?.contentX || 0) < shelf.farthest - 1
        onBack: if (shelf.horizontalView) shelf.horizontalView.contentX = Math.max(0, shelf.horizontalView.contentX - shelf.step)
        onForward: if (shelf.horizontalView) shelf.horizontalView.contentX = Math.min(shelf.farthest, shelf.horizontalView.contentX + shelf.step)
    }
    Text { width: parent.width; visible: !!shelf.section.error; text: shelf.section.error || ""; wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.statusNegative }
    Loader {
        width: parent.width
        active: !!shelf.section.header
        sourceComponent: shelf.section.header?.kind === "album" ? albumContext : otherContext
        Component { id: albumContext; SourceContextCard { objectName: "sourceContextCard"; viewport: shelf.viewport; key: shelf.section.header_key || "" } }
        Component { id: otherContext; SourcePageHeader { info: shelf.section.header || ({}) } }
    }
    Flow {
        width: parent.width; spacing: Metrics.gap8; visible: (shelf.section.tags || []).length > 0
        PillButton { text: I18n.tr("All", I18n.rev); onClicked: shelf.selectedTag = "" }
        Repeater { model: shelf.section.tags || []; PillButton { required property var modelData; text: modelData.name; onClicked: shelf.selectedTag = modelData.slug } }
    }
    Item {
        visible: !shelf.plain && (shelf.section.sortable === true || shelf.wrap)
        width: parent.width; height: Math.max(sorting.height, plays.height)
        SourceLibraryControls { id: sorting; anchors.verticalCenter: parent.verticalCenter; source: shelf.activeKey; listing: shelf.trackListing; entity: shelf.trackSection ? "track" : shelf.section.kind || "album"; choices: JSON.parse((shelf.trackSection ? tracks.choices : cards.choices) || "{}"); allowGrouping: !shelf.oneRow }
        // Every record of the section, in its order, or one at random: two
        // round buttons at the row's end (the owner, 2026-10-09).
        Row {
            id: plays
            anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; spacing: Metrics.gap8
            IconButton { objectName: "shelfPlayAll"; visible: shelf.wrap && cards.albums > 0; round: true; size: Metrics.button32; glyph: Icons.playerPlayFilled; filled: true; tip: I18n.tr("Play all", I18n.rev); onClicked: AlbumActions.playMany(shelf.albumIds(), false) }
            IconButton { objectName: "shelfPlayRandom"; visible: shelf.wrap && cards.albums > 1; round: true; size: Metrics.button32; glyph: Icons.arrowsShuffle; tip: I18n.tr("Play random", I18n.rev); onClicked: AlbumActions.play(cards.albumId(Math.floor(Math.random() * cards.albums), cards.rev), false) }
        }
    }
    Flickable {
        id: rail
        objectName: shelf.oneRow ? "sourceShelfContainer" : "sourceShelfRail"
        width: parent.width
        height: Math.max(grid.list ? Metrics.rowRich : shelf.railRowsShown * (CardLayout.cardHeight + Metrics.gridGap) - Metrics.gridGap + Metrics.cardRing * 2, grid.implicitHeight) + Metrics.gap8 // derived: reserve the card rows, rings included, or the ranked row before its view is polished
        visible: !shelf.trackSection && cards.albums > 0; contentWidth: grid.width; contentHeight: height
        interactive: !shelf.wrap && contentWidth > width; flickableDirection: Flickable.HorizontalFlick; boundsBehavior: Flickable.StopAtBounds; clip: true
        ScrollBar.horizontal: ViewportScrollBar {}
        AlbumGrid {
            id: grid
            // I keep a one-row shelf inside its horizontal viewport.
            width: shelf.oneRow || shelf.wrap || list ? rail.width : Metrics.cardRing * 2 + shelf.railColumns * shelf.viewportCardWidth + (shelf.railColumns - 1) * Metrics.gridGap // derived: the rail's columns of the same cards as the library grid
            height: implicitHeight; fitContent: true
            viewport: shelf.viewport
            fixedColumns: shelf.wrap || list ? 0 : shelf.oneRow ? shelf.section.size || shelf.viewportColumns : shelf.railColumns
            viewportX: rail.contentX; viewportWidth: rail.width
            round: shelf.section.round === true; roundIds: shelf.section.artist_cards || []; list: !shelf.oneRow && shelf.section.presentation === "ranked"
            Binding { target: grid.scrollView; property: "objectName"; value: shelf.oneRow ? "sourceShelfRail" : "albumGridView" }
            model: cards; onOpen: albumId => Navigation.go("album", albumId)
        }
    }
    Row {
        visible: tracks.count > 0; spacing: Metrics.gap8
        PillButton { text: I18n.tr("Play", I18n.rev); onClicked: fullTracks.playAll(false) }
        PillButton { text: I18n.tr("Shuffle", I18n.rev); onClicked: fullTracks.playAll(true) }
        PillButton { text: I18n.tr("Add to queue", I18n.rev); onClicked: fullTracks.queueAll() }
    }
    Loader {
        id: trackContent
        width: parent.width
        active: tracks.count > 0
        sourceComponent: shelf.oneRow ? trackRail : trackRows
        Component { id: trackRail; TrackCarousel { viewport: shelf.viewport; width: parent.width; model: tracks } }
        Component { id: trackRows; TrackList { width: parent.width; height: implicitHeight; fitContent: true; viewport: shelf.viewport; model: tracks } }
    }
    // More of the shelf comes in under what is there; while it is on its
    // way the button says so and takes no second click.
    PillButton {
        objectName: "shelfLoadMore"
        anchors.horizontalCenter: parent.horizontalCenter
        // Tag shelves have their own keys but no paging cursor. The cursor
        // belongs to the unfiltered shelf, so only that shelf can load it.
        visible: shelf.wrap && !shelf.plain && shelf.selectedTag === "" && (!!shelf.section.more || shelf.section.loading === true)
        enabled: shelf.section.loading !== true
        text: shelf.section.loading === true ? I18n.tr("Loading…", I18n.rev) : I18n.tr("Load more", I18n.rev)
        onClicked: Sources.command("section_more", shelf.activeKey, "")
    }

}
