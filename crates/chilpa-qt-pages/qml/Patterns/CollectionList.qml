import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"

// A plugin collection as rows, as QBZ's library lists draw it: tracks on
// the Tracks sheet, records, playlists, or a mix of kinds. Only the row
// count is virtualized, as in the grid; each row reads its entry from the
// collection's window. The screen's header and footer frame the rows, and
// the column names follow the header.
Item {
    id: list

    // The screen: its `about` and `state`, and where a menu is placed.
    required property var page
    required property var collection
    required property var actions
    required property var viewMode
    // The page's CollectionFiltering: column filters over the collection's copy.
    // Without it no column name can be filtered.
    property var filtering: null
    property Component header: null
    property alias footer: view.footer
    property alias topMargin: view.topMargin
    property alias bottomMargin: view.bottomMargin
    readonly property alias scrollView: view
    // How much of the viewport's top the column names cover once they stay in view.
    readonly property real overlap: names.height
    // The row a click picked; a track waits for a double click to play.
    property int selectedIndex: -1

    readonly property var about: page.about || ({})
    readonly property string plugin: about.plugin || ""
    readonly property bool favorites: about.actions?.favorite === true
    readonly property string rowKind: viewMode.rowKind
    // One entry per row, for the screen's seek and restore.
    readonly property int columns: 1
    readonly property real rowHeight: ({track: trackColumns.rich ? Metrics.rowRich : Metrics.rowCompact, release: Metrics.rowRelease,
        playlist: Metrics.rowPlaylist})[rowKind] || Metrics.rowFeed
    // Another collection, or the same one read again, starts unselected.
    readonly property double generation: page.state?.generation || 0
    onGenerationChanged: selectedIndex = -1
    // Rows from the copy, or narrowed again, are other rows.
    onCollectionChanged: {
        selectedIndex = -1
        if (topPending || collection !== filtering?.copy) showTop()
    }
    readonly property string columnFilters: filtering ? JSON.stringify(filtering.columns.filters) : ""
    // Another filter set starts at the top, as Tracks' list does when its model resets. The rows
    // shown stay where they are until the copy answers with the new set in one revision, or until
    // the view swaps to the copy (a first filter) or back to the collection. Only a count the copy
    // really asked for is waited for, so a later revision never moves the list.
    property bool topPending: false
    onColumnFiltersChanged: selectedIndex = -1
    Connections {
        target: list.filtering?.copy ?? null
        function onFiltersPendingChanged() {
            // Back on the collection, the swap itself goes to the top.
            if (list.filtering.copy.filtersPending) list.topPending = Object.keys(list.filtering.columns.filters).length > 0
        }
    }
    Connections {
        target: list.topPending && list.collection === list.filtering?.copy ? list.collection : null
        function onRevisionChanged() { list.showTop() }
    }
    function showTop() {
        topPending = false
        view.contentY = view.originY - view.topMargin
        kept.offset = view.contentY - view.originY
    }
    // The field a column filters, where the copy can filter it.
    // Only once the route is ready: before, the copy has nothing to filter.
    function filterOf(field) { return filtering && filtering.ready ? field : "" }

    // The row is the one playing when its queue entry is the player's.
    function isPlaying(entry) { return entry.kind === "track" && !!entry.path && entry.path === Player.path }

    function decode(text) { try { return JSON.parse(text || "{}") } catch (_) { return {} } }
    function entryAt(at, revision) { return decode(collection.entry(at, revision)) }
    function activate(entry, at) {
        selectedIndex = at
        // A list has no quick view to pin, so a record opens, as QBZ's list rows open it.
        if (entry.kind !== "track") actions.requestAction(entry, "open", 0, 0, false, at)
    }
    function menu(row, entry, x, y, at) {
        const point = row.mapToItem(page, x, y)
        actions.showMenu(entry, point.x, point.y, at)
    }

    // The columns of the Tracks sheet, so a track row lines up with TrackSheetHeader.
    TrackColumns {
        id: trackColumns
        width: view.width
        rich: SettingsModel.density === "rich"
        sheet: true
        optionalColumns: ["index", "art", "time", "quality"].concat(list.favorites ? ["favorite"] : [])
        showPlays: false
        showRating: false
        showSource: false
        rows: list.collection.count
    }

    // The Tracks sheet's cells over the columns a track row has; the cells it
    // lacks (source, plays, rating, format, bits, rate) are left out, and the time
    // cannot be filtered. Drawn by CollectionColumnHeader, which keeps the icons
    // on whole pixels where TrackSheetHeader follows the columns' fractions.
    readonly property var trackCells: {
        const c = trackColumns, names = c.names
        return [{field: "index", label: "#", x: c.indexX, width: c.showIndex ? c.index : 0},
                {field: "title", label: names.title, x: c.titleX, width: c.titleW, filter: filterOf("title")},
                {field: "artist", label: names.artist, x: c.artistX, width: c.artistW, filter: filterOf("artist")},
                {field: "album", label: names.album, x: c.albumX, width: c.albumW, filter: filterOf("album")},
                {field: "time", label: names.time, x: c.timeX, width: c.time},
                {field: "quality", label: names.quality, x: c.qualityX, width: c.quality, filter: filterOf("quality")},
                {field: "favorite", label: names.favorite, x: c.moreX, width: c.favorite, filter: filterOf("favorite")}]
    }

    // Where QBZ puts its list columns: the cells of CollectionReleaseRow and
    // CollectionFeedRow, which inset by one gap and space by one gap.
    readonly property real inner: view.width - Metrics.gap12 * 2 // derived: the rows' inset on both sides
    readonly property var releaseCells: {
        const x = Metrics.gap12 * 2 + Metrics.colArt // derived: inset, cover cell and a gap
        const item = Math.max(0, inner - Metrics.colArt - Metrics.colLabel - Metrics.colQualityWide - Metrics.colYear
            - Metrics.button32 - Metrics.gap4 - Metrics.gap12 * 5) // derived: CollectionReleaseRow's title cell
        const label = x + item + Metrics.gap12, quality = label + Metrics.colLabel + Metrics.gap12
        return [{field: "item", label: I18n.tr("Item", I18n.rev), x: x, width: item, filter: filterOf("artist")},
                {field: "label", label: I18n.tr("Label", I18n.rev), x: label, width: Metrics.colLabel, filter: filterOf("label")},
                {field: "quality", label: I18n.tr("Quality", I18n.rev), x: quality, width: Metrics.colQualityWide, filter: filterOf("quality")},
                {field: "year", label: I18n.tr("Year", I18n.rev), x: quality + Metrics.colQualityWide + Metrics.gap12, width: Metrics.colYear,
                 center: true, filter: filterOf("year")}]
    }
    readonly property var feedCells: {
        const x = Metrics.gap12 * 2 + Metrics.artFeed // derived: inset, cover and a gap
        const item = Math.max(0, inner - Metrics.artFeed - Metrics.colKind - Metrics.colQualityWide - Metrics.feedHeart
            - Metrics.button30 - Metrics.gap12 * 6) // derived: CollectionFeedRow's title cell
        const kind = x + item + Metrics.gap12
        return [{field: "item", label: I18n.tr("Item", I18n.rev), x: x, width: item, filter: filterOf("artist")},
                {field: "type", label: I18n.tr("Type", I18n.rev), x: kind, width: Metrics.colKind, filter: filterOf("kind")},
                {field: "quality", label: I18n.tr("Quality", I18n.rev), x: kind + Metrics.colKind + Metrics.gap12, width: Metrics.colQualityWide,
                 filter: filterOf("quality")}]
    }

    CollectionDrag { id: trackDrag; list: list; actions: list.actions }

    // The view's count model is read through it, so it has the new count first.
    KeptOffset { id: kept; view: view; rows: list.collection.count }
    // The view takes its first count at creation, which the keeper never sees
    // change: it is armed here, at the place the view starts.
    Component.onCompleted: { kept.seen = kept.rows; kept.offset = view.contentY - view.originY }

    // Rows end at the column names once those stay at the top, as Tracks' rows end at
    // its sheet header and QBZ's at its list header: nothing scrolls under them. The
    // view stays put; only the edge its rows are cut at moves.
    Item {
        id: rowsClip
        objectName: "collectionRowsClip"
        anchors.fill: parent
        anchors.topMargin: names.rest < 0 ? names.height : 0
        clip: true

        ListView {
            id: view
            // Sized by the list, not the clip: the clip may take its size after the view
            // completes, and a header laid out at no width placed the view at its rows.
            y: -rowsClip.anchors.topMargin
            width: list.width
            height: list.height
            clip: true
            model: kept.rows
            // QBZ's own gaps between rows: none for tracks, 4 for records, 2 otherwise.
            spacing: list.rowKind === "track" ? 0 : list.rowKind === "release" ? Metrics.gap4 : Metrics.gap2
            reuseItems: true
            cacheBuffer: list.rowHeight * 4 // derived: four rows ready on each side
            boundsBehavior: Flickable.StopAtBounds
            header: Column {
                // Where the column names sit at rest, under the page header.
                readonly property real namesTop: pageHead.height
                width: view.width
                Loader { id: pageHead; width: parent.width; sourceComponent: list.header }
                Item { width: parent.width; height: names.height }
            }
            delegate: list.rowKind === "track" ? trackRow : list.rowKind === "release" ? releaseRow
                : list.rowKind === "playlist" ? playlistRow : feedRow
            ScrollBar.vertical: ViewportScrollBar {
                objectName: "collectionListScrollBar"
                policy: ScrollBar.AsNeeded
                gutter: Metrics.pageGutter
                bottomClearance: view.bottomMargin >= Metrics.contentBottom ? Metrics.floatingPlayerClearance : 0
                // Beside the view, outside the rows' clip.
                overlayParent: list
                viewportHovered: viewHover.hovered
            }
            HoverHandler { id: viewHover; acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad }
        }
    }

    // The filter trail and the column names: in place under the page header, then
    // kept at the top of the viewport once it scrolls past, as Tracks keeps its trail
    // and sheet header over its rows. The rows end at its bottom edge, so it needs no
    // fill of its own and the page's background shows through it.
    Item {
        id: names
        objectName: "collectionColumnNames"
        readonly property real rest: view.headerItem ? view.headerItem.y + view.headerItem.namesTop - view.contentY : 0
        width: view.width
        height: filterBar.height + (namesLoader.item ? namesLoader.item.height : 0)
        y: Math.max(0, rest)
        // Pinned, the strip sits past the rows' clip, where no row takes a press and the
        // wheel moves nothing, as over Tracks' sheet header. The filter cells take their
        // taps, and the arrow shows a click here does nothing.
        MouseArea { anchors.fill: parent; enabled: names.rest < 0; acceptedButtons: Qt.AllButtons; cursorShape: Qt.ArrowCursor }
        CollectionFilterBar {
            id: filterBar
            width: parent.width
            filtering: list.filtering
            viewport: list.page
        }
        // An unloaded Loader keeps the size of what it held: the strip reads its item's.
        Loader {
            id: namesLoader
            y: filterBar.height
            width: parent.width
            sourceComponent: list.rowKind === "playlist" ? null : columnNames
        }
    }
    Component {
        id: columnNames
        CollectionColumnHeader {
            cells: list.rowKind === "track" ? list.trackCells : list.rowKind === "release" ? list.releaseCells : list.feedCells
            filters: list.filtering ? list.filtering.columns.filters : ({})
            onRequested: (field, label, anchor) => filterBar.show(field, anchor)
        }
    }

    Component {
        id: trackRow
        CollectionTrackRow {
            id: row
            required property int index
            entry: list.entryAt(index, list.collection.revision)
            rowIndex: index
            plugin: list.plugin
            drag: trackDrag?.carry ?? null
            cols: trackColumns
            favorites: list.favorites
            favoriteBusy: list.actions.favoriteBusy(entry.rowToken)
            working: list.actions.preparing(entry.rowToken)
            playing: list.isPlaying(entry)
            enabled: !!entry.rowToken
            selected: list.selectedIndex === index
            onActivated: list.activate(entry, index)
            // The whole list shown plays from it, filtered or not.
            onPlayed: list.actions.playList(entry, index)
            onMenuRequested: (x, y) => list.menu(row, entry, x, y, index)
            onFavoriteRequested: on => list.actions.requestAction(entry, "favorite", 0, 0, on, index)
            onReferenceRequested: reference => list.actions.follow(reference)
        }
    }
    Component {
        id: releaseRow
        CollectionReleaseRow {
            id: row
            required property int index
            width: view.width
            entry: list.entryAt(index, list.collection.revision)
            rowIndex: index
            plugin: list.plugin
            enabled: !!entry.rowToken
            selected: list.selectedIndex === index
            onActivated: list.activate(entry, index)
            onMenuRequested: (x, y) => list.menu(row, entry, x, y, index)
        }
    }
    Component {
        id: playlistRow
        CollectionPlaylistRow {
            id: row
            required property int index
            width: view.width
            entry: list.entryAt(index, list.collection.revision)
            rowIndex: index
            plugin: list.plugin
            enabled: !!entry.rowToken
            selected: list.selectedIndex === index
            onActivated: list.activate(entry, index)
            onPlayed: list.actions.requestAction(entry, "play", 0, 0, false, index)
            onMenuRequested: (x, y) => list.menu(row, entry, x, y, index)
        }
    }
    Component {
        id: feedRow
        CollectionFeedRow {
            id: row
            required property int index
            width: view.width
            entry: list.entryAt(index, list.collection.revision)
            rowIndex: index
            plugin: list.plugin
            favorites: list.favorites
            playing: list.isPlaying(entry)
            enabled: !!entry.rowToken
            selected: list.selectedIndex === index
            onActivated: list.activate(entry, index)
            onPlayed: list.actions.requestAction(entry, "play", 0, 0, false, index)
            onMenuRequested: (x, y) => list.menu(row, entry, x, y, index)
            onReferenceRequested: reference => list.actions.follow(reference)
        }
    }
}
