import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/query/qml/Components"
import "qrc:/qt/qml/app/chilpa/query/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/query/qml/Patterns/ColumnChoices.js" as ColumnChoices

// Library (design/02 9, design/06): the filter columns in cascade and
// the records they leave, as cards or as rows. A fixed layout with no scroll of
// its own: only the columns and the result scroll.
Item {
    id: page
    // The records, or the tracks without an album: each view keeps its own place.
    readonly property var scrollView: Library.albumless ? looseTracks.item?.rows ?? null : result.scrollView
    readonly property string scrollScope: Library.albumless ? "albumless" : ""
    // The user's own choice (a pane, a search, the sources, the order, the grouping) is the page's answer
    // and ends a place on its way; a refresh from a scan or a sync, Library.rev alone, does not.
    readonly property string chosen: JSON.stringify([Library.queryText, Library.queries, Library.excludedSources, Library.qualities, Library.formats, Library.order, page.group])
    onChosenChanged: Visit.moved(page.scrollView)

    // The filter columns turned on in the sources popover, kept.
    property var panes: ColumnChoices.initial(SettingsModel)
    function togglePane(column) { page.panes = ColumnChoices.toggle(page.panes, column, SettingsModel, Library) }
    // The columns' height while their grip is dragged, or -1.
    property real dragged: -1
    // The columns' height when the grip was pressed.
    property real grabbed: 0
    readonly property bool panesShown: SettingsModel.panesOpen && (toggle.refineMode || page.panes.length > 0)
    readonly property real panesHeight: !panesShown ? 0
        : dragged >= 0 ? dragged
        : toggle.refineMode ? Number(SettingsModel.kept("ui.library.refineHeight")) || panes.gripStart
        : SettingsModel.panesHeight > 0 ? SettingsModel.panesHeight : Metrics.panesHeight
    readonly property bool grid: SettingsModel.libraryView === "grid"
    readonly property bool nerdy: SettingsModel.libraryView === "nerdy"
    property string group: SettingsModel.kept("ui.library.group")
    // The list's columns; genre stays off until asked for.
    property var listColumns: (SettingsModel.kept("ui.library.listColumns") || "year,tracks,duration,rating,source").split(",").filter(c => c !== "" && c !== "-")

    property var nerdyColumns: (SettingsModel.kept("ui.library.nerdyColumns") || "tracks,format,codec,rate,bits,channels,bytes,duration_ms,year,source,artwork").split(",").filter(c => c !== "" && c !== "-")

    TrackListModel {
        id: tracks
        kind: "library"
        filterRev: Library.rev + Library.contentRev
        playingPath: Player.path
    }
    AlbumGridModel {
        id: records
        kind: "library"
        group: page.group
        filterContext: String(Library.rev)
        contentRev: Library.rev + Library.contentRev
        columns: result.columns
    }

    ScreenHead {
        id: head
        x: Metrics.contentX
        y: Metrics.contentTop
        width: page.width - Metrics.contentX * 2 // derived: padding on both sides
        title: I18n.tr("Library", I18n.rev)
        count: Library.summary
        countRight: true
        countTool: IconButton {
            objectName: "libraryCountInfo"
            enabled: Library.countDetails !== ""
            tip: I18n.tr("Library counts", I18n.rev)
            glyph: Icons.infoCircle
            round: true
            onClicked: countDetails.open()
        }

        IconButton {
            id: sourceButton
            anchors.verticalCenter: parent.verticalCenter
            tip: I18n.tr("Sources and quality", I18n.rev)
            glyph: Icons.adjustmentsHorizontal
            round: true
            checked: Library.extraFiltered || sources.opened
            onClicked: sources.opened ? sources.close() : sources.open()

            SourcesPopover {
                id: sources; objectName: "librarySources"
                x: sourceButton.width - width
                y: sourceButton.height + Metrics.gap6
                panes: page.panes
                onPaneToggled: (column) => page.togglePane(column)
                onPanesReordered: columns => { page.panes = ColumnChoices.reorder(page.panes, columns, SettingsModel) }
            }
        }
        SortButton {
            value: Library.order
            options: [
                { value: "artist", text: I18n.tr("Artist", I18n.rev) },
                { value: "album", text: I18n.tr("Album", I18n.rev) },
                { value: "year", text: I18n.tr("Year", I18n.rev) },
                { value: "added", text: I18n.tr("Date added", I18n.rev), descending: true },
                { value: "title", text: I18n.tr("Title", I18n.rev) },
                { value: "plays", text: I18n.tr("Most played", I18n.rev), descending: true },
                { value: "duration", text: I18n.tr("Duration", I18n.rev) }
            ]
            onPicked: (value) => Library.order = value
        }
        SortButton {
            objectName: "libraryGrouping"
            visible: !Library.albumless
            anchors.verticalCenter: parent.verticalCenter
            glyph: Icons.stack2
            directed: false
            value: page.group
            options: [
                { value: "", text: I18n.tr("No grouping", I18n.rev) },
                { value: "letter", text: I18n.tr("By letter", I18n.rev) },
                { value: "artist", text: I18n.tr("By artist", I18n.rev) },
                { value: "year", text: I18n.tr("By year", I18n.rev) },
                { value: "decade", text: I18n.tr("By decade", I18n.rev) },
                { value: "genre", text: I18n.tr("By genre", I18n.rev) },
                { value: "label", text: I18n.tr("By label", I18n.rev) },
                { value: "composer", text: I18n.tr("By composer", I18n.rev) },
                { value: "quality", text: I18n.tr("By quality", I18n.rev) },
                { value: "source", text: I18n.tr("By source", I18n.rev) },
                { value: "added", text: I18n.tr("By date added", I18n.rev) },
                { value: "type", text: I18n.tr("By release type", I18n.rev) },
                { value: "plays", text: I18n.tr("By plays", I18n.rev) }
            ]
            onPicked: (value) => { page.group = value; SettingsModel.keep("ui.library.group", value) }
        }
    }

    LibraryCountDialog { id: countDetails }

    // Which sources count, then the query's conditions after a rule.
    Item {
        id: crumbs
        anchors.top: head.bottom
        x: head.x
        width: head.width - toggle.width - Metrics.gap8
        height: Metrics.breadcrumb
        SourcesScope { id: scope; anchors.verticalCenter: parent.verticalCenter }
        Rectangle { visible: chips.visible; x: scope.width + Metrics.gap8; anchors.verticalCenter: parent.verticalCenter; width: Metrics.hairline; height: Metrics.sourcesScopeRule; color: Theme.color.strokeHairline }
    }
    QueryChipRow {
        id: chips
        anchors.verticalCenter: crumbs.verticalCenter
        x: crumbs.x + scope.width + Metrics.gap8 * 2 + Metrics.hairline // derived: the rule and its gaps
        width: Math.max(0, toggle.x - x - Metrics.gap8)
        clip: true
        suppressed: toggle.refineShown
        onEdited: (query) => Library.applyQuery(query)
        onOpenAsked: toggle.show(true)
    }
    RefineSwitch {
        id: toggle
        narrow: panes.narrow
        anchors.right: head.right
        anchors.verticalCenter: crumbs.verticalCenter
    }

    RefineArea {
        id: panes
        objectName: "panesArea"
        anchors.top: crumbs.bottom
        x: head.x
        width: head.width
        height: toggle.refineMode ? fit(page.panesHeight) : page.panesHeight
        visible: page.panesShown
        refineMode: toggle.refineMode
        room: page.height - y - Metrics.contentBottom
        summary: Library.showing
        columns: Component { LibraryPanes { shown: Library.albumless ? page.panes.filter(c => c !== "album") : page.panes } }
    }

    ResizeHandle {
        id: grip
        objectName: "panesGrip"
        visible: page.panesShown
        vertical: false
        anchors.top: panes.bottom
        anchors.horizontalCenter: panes.horizontalCenter
        width: head.width
        onStarted: page.grabbed = toggle.refineMode ? panes.height : page.panesHeight
        onMoved: (delta) => page.dragged = toggle.refineMode ? panes.gripClamp(page.grabbed + delta, page.height)
            : Math.max(Metrics.panesMin, Math.min(Metrics.panesMax, page.grabbed + delta))
        onReleased: {
            if (page.dragged >= 0 && toggle.refineMode)
                SettingsModel.keep("ui.library.refineHeight", String(Math.round(page.dragged)))
            else if (page.dragged >= 0)
                SettingsModel.panesHeight = Math.round(page.dragged)
            page.dragged = -1
        }
    }

    LibraryToolbar {
        id: toolbar
        anchors.top: page.panesShown ? grip.bottom : crumbs.bottom
        anchors.topMargin: page.panesShown ? 0 : Metrics.gap12
        x: head.x
        width: head.width
        tracks: tracks
        albums: records
        summary: Library.showing
        enabled: !Library.busy
        albumless: Library.albumless
        onAlbumlessToggled: Library.showAlbumless(!Library.albumless)
        columns: page.nerdy ? page.nerdyColumns : page.listColumns
        onColumnsChosen: (columns) => {
            if (page.nerdy) page.nerdyColumns = columns
            else page.listColumns = columns
            SettingsModel.keep(page.nerdy ? "ui.library.nerdyColumns" : "ui.library.listColumns", columns.join(",") || "-")
        }
    }

    // The records the columns leave, as cards or as rows.
    AlbumGrid {
        id: result
        objectName: "libraryAlbums"
        visible: !Library.albumless && (records.albums > 0 || !Library.busy)
        anchors.top: toolbar.bottom
        anchors.topMargin: Metrics.gap12
        anchors.bottom: parent.bottom
        anchors.bottomMargin: page.nerdy ? Metrics.playerSpace + Metrics.playerBottom + Metrics.gap16 : 0
        x: head.x
        width: head.width
        bottomInset: page.nerdy ? Metrics.gap8 : Metrics.contentBottom
        list: !page.grid
        technical: page.nerdy
        listColumns: page.listColumns
        technicalColumns: page.nerdyColumns
        model: records
        onOpen: (albumId) => Navigation.go("album", albumId)
    }
    LibraryTrackCollection {
        id: looseTracks
        objectName: "albumlessList"
        anchors.fill: result
        model: tracks
    }
    ZeroResults { anchors.top: toolbar.bottom; x: head.x; active: !Library.albumless && records.albums === 0 && !Library.busy }
    ShelfSkeleton {
        anchors.fill: result
        visible: Library.busy && (Library.albumless ? !looseTracks.published : records.albums === 0)
        tracks: Library.albumless || !page.grid
        oneRow: false
        count: Metrics.shelfLimit
    }
}
