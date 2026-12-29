import QtQuick
import Qt.labs.qmlmodels
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as Tools
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
// The one track list (frontend ADR-0006): configured by properties, never
// forked. Rows are recycled; hover and clicks are resolved here, once for
// the whole list, so a row carries no mouse handling of its own.
Item {
    id: list

    readonly property bool viTrackList: true
    property alias cursorRow: viCursor.row
    activeFocusOnTab: true

    function viAction(action) { viCursor.run(action) }
    Tools.ViCursor { id: viCursor; host: list; view: view; menu: actions; ratings: Ratings }

    property TrackListModel model
    readonly property bool snapshotRows: model && model.kind === "tracks"
    property bool rich: SettingsModel.density === "rich"
    property bool showArtist: true
    property bool showAlbum: true
    property bool showSource: model && model.kind !== "album" && model.kind !== "source"
    property bool showArt: true
    property bool showPlays: false
    property bool showRating: true
    property bool sheet: false
    property var optionalColumns: []
    property bool header: true
    // Detail pages put their controls in the same viewport as the recycled rows.
    property real introHeight: -1
    property alias footer: view.footer
    property bool sourcePlaylistArt: false
    // How far right of the rows the scrollbar sits: in the middle of the
    // page's margin, unless the screen puts something there.
    property real scrollGutter: Metrics.pageGutter
    property Item scrollbarOverlay: null
    property real scrollbarEdge: NaN
    property real visibleLeft: 0
    property real visibleRight: width
    // Grow with the rows instead of scrolling: a list inside a page that
    // scrolls as a whole.
    property bool fitContent: false
    // A page keeps row slots at full height and builds only nearby contents.
    property Flickable viewport: null
    property bool prefetch: true
    readonly property real visibleTop: view.visibleContentTop
    // Room below the last row, for what floats over the list.
    property int bottomInset: 0
    // Titles that reorder the list, and the order in use.
    property bool sortable: false
    property string order
    // Playlist-only affordances. Multi-select is opt-in; custom order is the
    // only order that may be dragged or moved with arrows.
    property bool selectionMode: false
    // Rows move with their arrows; a removable list takes one out from its end (the model's "remove").
    property bool reorderable: false; property bool removable: false
    property bool groupActionsEnabled: true
    // What this screen adds to a row: an action, { text, glyph }, at its end
    // and in its menu, and what it notes beside the title of a track.
    property var rowAction: null
    property var rowNote: null

    signal rowActed(int row)
    signal sortRequested(string order)
    signal userScrollStarted()

    readonly property alias contentHeight: view.contentHeight
    // The list itself, for a screen that groups its rows or jumps in them.
    readonly property alias rows: view
    readonly property alias columns: columns

    implicitHeight: fitContent ? (header ? Metrics.rowHeader : 0) + view.contentHeight : 0

    // Where the list was when its model is read again: the row at the top
    // and how far into it. A view goes back to its top on a reset, and a
    // queue is read again on every change; the same list stays where it was.
    property alias place: keptViewport.place
    Tools.TrackListViewport { id: keptViewport; model: list.model; view: view }
    Tools.PlayingSeek { host: keptViewport; model: list.model; view: view; visit: Navigation.visit; inset: list.bottomInset }
    function positionAt(row, mode) { keptViewport.positionAt(row, mode) }
    function jumpTo(row) { keptViewport.jumpTo(row) }
    function identity() { return keptViewport.identity() }
    function keepPlace() { keptViewport.keep() }
    function restorePlace() { keptViewport.restore() }

    // The rows' reset, for the columns to read their widest texts again.
    property int rowsRev: 0
    Connections { target: list.model; function onModelReset() { list.rowsRev++ } }

    Tools.TrackColumns {
        id: columns
        width: list.width
        widest: !list.rich && list.model && typeof list.model.widest === "function"
            ? JSON.parse(list.model.widest(list.rowsRev + (list.model.count || 0)) || "{}") : ({})
        rich: list.rich
        sheet: list.sheet
        viewportLeft: list.visibleLeft
        viewportRight: list.visibleRight
        optionalColumns: list.optionalColumns
        showArtist: list.showArtist
        showAlbum: list.showAlbum
        showSource: list.showSource
        showArt: list.showArt
        showPlays: list.showPlays
        showRating: list.showRating
        reorder: list.reorderable && !list.selectionMode; removable: list.removable && !list.selectionMode; action: list.selectionMode ? null : list.rowAction
        rows: list.model ? list.model.count : 0
    }

    TrackHeader {
        id: head
        parent: view.headerItem || list
        y: Math.max(0, list.introHeight)
        visible: list.header
        height: list.header ? Metrics.rowHeader : 0
        cols: columns
        sortable: list.sortable
        order: list.order
        onSortRequested: (order) => list.sortRequested(order)
    }

    Tools.MotionListView {
        id: view
        motionViewport: list.viewport
        objectName: "trackListView"

        property int hovered: -1
        // The row whose artist is under the pointer, which a click opens.
        property int artistHovered: -1
        property int albumHovered: -1
        property int ratingHovered: 0
        // 1 the heart, 2 the menu button, of the row under the pointer.
        property int actionHovered: 0
        // 1 the arrow up, 2 the arrow down, of the row under the pointer.
        property int moveHovered: 0
        readonly property bool scrollbarHeld: !!ScrollBar.vertical && ScrollBar.vertical.pressed // a drag, for the pool (TrackListViewport)

        anchors { top: list.introHeight < 0 ? head.bottom : parent.top; bottom: parent.bottom; left: parent.left; right: parent.right }
        header: list.introHeight < 0 ? null : intro
        Component { id: intro; Item { width: view.width; height: list.introHeight + head.height } }
        interactive: !list.fitContent
        clip: !list.fitContent
        model: list.model
        reuseItems: true
        // Off the screen a current row and a pooled one stay alive: the playing mark would move there (QBZ).
        currentIndex: -1
        // A growing list retains its slots; the outer viewport windows their
        // contents. A standalone list caches a quarter screen on each side, unless
        // it has section bands: then the view places far rows by an
        // estimate the bands throw off (4% on 22,000 tracks grouped by
        // name), and with a cache a jump drew its rows where the estimate
        // put them, off the screen, leaving it blank.
        cacheBuffer: list.fitContent ? Metrics.fitContentBuffer : view.section.property !== "" ? 0 : Math.max(0, height * Metrics.trackScrollCacheShare)
        bottomMargin: list.bottomInset
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar {
            objectName: "trackListScrollbar"
            overlayParent: list.scrollbarOverlay || list
            z: 2
            onPressedChanged: if (pressed) list.userScrollStarted()
            policy: list.fitContent ? ScrollBar.AlwaysOff : ScrollBar.AsNeeded
            gutter: list.scrollGutter
            rightEdge: list.scrollbarEdge
            bottomClearance: Math.min(list.bottomInset, Metrics.floatingPlayerClearance)
            viewportHovered: pointer.containsMouse
        }

        delegate: list.snapshotRows ? track : kinds
        // Each kind of row is recycled among its own: a track that comes back as the header of
        // a work, or the line after it, works out all of itself again while the list moves.
        DelegateChooser {
            id: kinds
            role: "rowKind"
            DelegateChoice { roleValue: 0; delegate: track }
            DelegateChoice { roleValue: 3; Row {} }
            DelegateChoice { Row {} }
        }
        Component { id: track; Row {} }
        component Row: TrackRow {
            required property var model
            // Hidden columns and pooled rows read no optional roles, a pooled row answers no pointer and lets its cover go, and a list that scrolls itself keeps each built body through its pool.
            resident: !list.fitContent && !list.viewport
            rowKind: list.snapshotRows ? 0 : model.rowKind
            number: list.snapshotRows ? index + 1 : model.number || 0
            position: list.snapshotRows ? "" : model.position || ""
            headerLabel: list.snapshotRows ? "" : model.headerLabel || ""
            headerMeta: list.snapshotRows ? "" : model.headerMeta || ""
            immediate: visible && y + height > list.visibleTop && y < list.visibleTop + (list.viewport ? list.viewport.height : view.height)
            inViewport: visible && (!list.viewport || immediate || list.prefetch && y + height >= list.visibleTop - list.viewport.height && y < list.visibleTop + list.viewport.height * 2)
            sourceName: columns.sourceShown ? model.sourceName || "" : ""
            composer: Prefs.trackComposers || columns.composerShown ? model.composer || "" : ""
            bitDepth: columns.bitsShown ? model.bitDepth || 0 : 0
            sampleRate: columns.rateShown ? model.sampleRate || 0 : 0
            format: columns.formatShown ? model.format || "" : ""
            quality: inViewport && columns.qualityShown ? model.quality || "" : ""
            tier: columns.qualityShown ? model.tier || 0 : 0
            qualityDetail: columns.sheet && columns.qualityShown ? model.qualityDetail || "" : ""
            duration: columns.timeShown ? model.duration || "" : ""
            plays: columns.playsShown ? model.plays || 0 : 0
            art: !inViewport || rowKind === 0 && !columns.artShown ? "" : list.sourcePlaylistArt && rowKind === 0 ? Sources.trackArt(trackId, Library.remoteArtRev).toString() || model.art : model.art || ""
            credits: inViewport ? JSON.parse(model.credits || "{}") : ({})
            note: inViewport && list.rowNote ? list.rowNote(trackId) : ""
            explicitContent: model.explicitContent === true
            aiGenerated: model.aiGenerated === true
            headerGlyph: list.model && list.model.kind === "listenlist" ? (headerLabel === I18n.tr("History", I18n.rev) ? Lucide.rotateCcwClock : headerLabel === I18n.tr("Up next", I18n.rev) ? Lucide.listVideo : "") : ""
            headerIconFamily: headerGlyph !== "" ? Lucide.font : ""
            headerWork: !list.snapshotRows && (model.headerWork || false); headerDepth: list.snapshotRows ? 0 : model.headerDepth || 0
            headerComposer: list.snapshotRows ? "" : model.headerComposer || ""
            headerComposerTarget: list.snapshotRows ? "" : model.headerComposerTarget || ""
            sourceInfo: columns.sourceShown ? JSON.parse(model.sourceInfo || "{}") : ({})
            albumHovered: index === view.albumHovered
            cols: columns
            rating: inViewport && columns.ratingShown ? Ratings.stars("track", trackId, Ratings.rev) : 0
            favorite: inViewport && columns.favoriteShown && Ratings.favorite("track", trackId, Ratings.rev)
            ratingPreview: index === view.hovered ? view.ratingHovered : 0
            hovered: index === view.hovered || list.activeFocus && index === list.cursorRow
            actionHovered: visible && index === view.hovered ? view.actionHovered : 0
            moveHovered: visible && index === view.hovered ? view.moveHovered : 0
            artistHovered: index === view.artistHovered
            selectionMode: list.selectionMode
            groupActionsEnabled: list.groupActionsEnabled
            groupStart: ListView.section !== "" && ListView.section !== ListView.previousSection
            ListView.onPooled: pooled = true; ListView.onReused: pooled = false
        }

        onContentYChanged: pointer.scrolled()
    }

    TrackListPointer {
        id: pointer
        anchors.fill: view
        anchors.rightMargin: list.fitContent ? 0 : Metrics.gap10
        host: list
        rows: view
        cols: columns
        menu: actions
        groupMenu: discMenu
        measure: credit
    }

    CreditLine { id: credit; visible: false } // where each artist of a row's credit is; one for the list
    TrackMenu { id: actions; objectName: "trackMenu"; model: list.model; rowAction: list.rowAction; onRowActed: row => list.rowActed(row) }
    QueueMenu { id: discMenu; model: list.model; z: 3 }
}
