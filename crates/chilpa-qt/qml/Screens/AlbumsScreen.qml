import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/sources/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns" as ControlsUi

// Albums (design/06): every record in the library, as cards or as rows,
// through the sources and qualities chosen, and grouped or not. It scrolls
// over a snapshot of ids and reads its records a page at a time, so ten
// thousand scroll like ten. With `source`, a source's listing on the same grid.
Item {
    id: page
    readonly property alias scrollView: grid.scrollView

    // "<plugin> <address>" of a source's listing, or empty for the library.
    property string source
    property string membership
    readonly property var about: source ? JSON.parse(Sources.page(source, Library.remoteRev) || "{}") : ({})
    property bool rows: SettingsModel.kept("ui.albums.view") === "list"
    // The list's columns; genre stays off until asked for.
    property var listColumns: (SettingsModel.kept("ui.albums.listColumns") || "year,tracks,duration,rating,source").split(",").filter(c => c !== "" && c !== "-")
    property string group: SettingsModel.kept("ui.albums.group")

    AlbumGridModel {
        id: all
        objectName: "albumsPageModel"
        kind: page.source ? "source" : "all"
        key: page.source ? page.source + (page.membership ? " " + page.membership : "") : ""
        order: page.source ? sourceControls.sort : Library.albumOrder
        group: page.source ? sourceControls.grouped : page.group
        filter: find.typed
        filterContext: page.source ? "" : JSON.stringify([Array.from(Library.excludedSources), Array.from(Library.qualities), Array.from(Library.formats), Library.favoritesOnly, Library.groupVersions, Library.groupSources])
        contentRev: Library.contentRev + Library.rev + Library.remoteRev + Library.remoteArtRev
        columns: grid.columns
    }

    SourceEntityHeader {
        id: entityHead
        pageInset: true
        currentPage: page.visible && !!page.source
        info: page.about.header || ({})
    }

    ScreenHead {
        id: head
        objectName: "albumsPageHeading"
        x: Metrics.contentX
        y: entityHead.active ? entityHead.y + entityHead.height + Metrics.gap16 : Metrics.contentTop
        width: page.width - Metrics.contentX * 2 // derived: padding on both sides
        title: entityHead.active ? "" : page.source ? page.about.title || page.about.name || "" : I18n.tr("Albums", I18n.rev)
        count: !all.ready || all.error !== "" ? "" : page.about.entity === "playlist" ? I18n.trCount("{} playlist", "{} playlists", all.albums, I18n.rev)
            : page.about.entity === "label" ? I18n.trCount("{} label", "{} labels", all.albums, I18n.rev)
            : page.about.entity === "artist" ? I18n.trCount("{} artist", "{} artists", all.albums, I18n.rev) : I18n.trCount("{} album", "{} albums", all.albums, I18n.rev)
        flexible: find

        SettledSearchField {
            id: find
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(0, Math.min(Metrics.screenSearch, head.flexibleRoom))
            placeholder: I18n.tr("Filter albums", I18n.rev)
        }
        SourceLibraryControls { id: sourceControls; visible: !!page.source; source: page.source; entity: page.about.entity || "album"; choices: JSON.parse(all.choices || "{}") }
        SortButton {
            id: sort
            visible: !page.source
            anchors.verticalCenter: parent.verticalCenter
            value: Library.albumOrder
            options: [
                { value: "artist", text: I18n.tr("Artist", I18n.rev) },
                { value: "title", text: I18n.tr("Title", I18n.rev) },
                { value: "year", text: I18n.tr("Year", I18n.rev), descending: true },
                { value: "added", text: I18n.tr("Date added", I18n.rev), descending: true },
                { value: "played", text: I18n.tr("Most played", I18n.rev), descending: true },
                { value: "last_played", text: I18n.tr("Recently played", I18n.rev), descending: true }
            ]
            onPicked: (value) => Library.albumOrder = value
        }
        SortButton {
            id: grouping
            objectName: "albumsGrouping"
            visible: !page.source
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
            onPicked: (value) => { page.group = value; SettingsModel.keep("ui.albums.group", value) }
        }
        IconButton {
            id: filterButton
            visible: !page.source
            anchors.verticalCenter: parent.verticalCenter
            tip: I18n.tr("Quality, format and source filters", I18n.rev)
            glyph: Icons.filter
            round: true
            checked: Library.extraFiltered || filters.opened
            onClicked: filters.opened ? filters.close() : filters.open()

            SourcesPopover {
                id: filters
                x: filterButton.width - width
                y: filterButton.height + Metrics.gap6
            }
        }
        AlbumColumnsGear {
            visible: page.rows
            anchors.verticalCenter: parent.verticalCenter
            shown: page.listColumns
            onChosen: (columns) => { page.listColumns = columns; SettingsModel.keep("ui.albums.listColumns", columns.join(",") || "-") }
        }
        SegmentedControl {
            id: views
            anchors.verticalCenter: parent.verticalCenter
            options: [
                { glyph: Icons.list, tip: I18n.tr("List", I18n.rev) },
                { glyph: Icons.layoutGrid, tip: I18n.tr("Grid", I18n.rev) }
            ]
            current: page.rows ? 0 : 1
            onActivated: (index) => {
                page.rows = index === 0
                SettingsModel.keep("ui.albums.view", page.rows ? "list" : "grid")
            }
        }
    }

    // The section's tabs, then what the records are to the listener. A
    // membership is a toggle: none chosen is every record, so it has no
    // "All" of its own to be confused with the tabs' first.
    Row {
        id: kinds
        readonly property var memberships: (page.about.memberships || []).length > 1 ? page.about.memberships : []
        anchors.top: head.bottom
        x: head.x
        spacing: Metrics.gap8
        visible: memberships.length > 0 || (page.about.tabs || []).length > 0 || !!page.about.next
        height: visible ? implicitHeight : 0

        SourceTabs { model: page.about.tabs || [] }
        Rectangle {
            visible: kinds.memberships.length > 0 && (page.about.tabs || []).length > 0
            anchors.verticalCenter: parent.verticalCenter
            width: 1
            height: Metrics.iconNav
            color: Theme.color.strokeHairline
        }
        SourcePaging { about: page.about }
        Repeater {
            model: kinds.memberships
            PillButton {
                required property string modelData
                kind: page.membership === modelData ? "primary" : "secondary"
                text: ({ favorites: I18n.tr("Favorites", I18n.rev), purchases: I18n.tr("Purchases", I18n.rev) })[modelData] || modelData
                onClicked: page.membership = page.membership === modelData ? "" : modelData
            }
        }
    }

    ControlsUi.CollectionPlayback {
        id: actions
        visible: !page.source
        anchors.top: kinds.bottom
        anchors.topMargin: visible ? Metrics.gap12 : 0
        x: head.x
        availableWidth: head.width
        height: visible ? implicitHeight : 0
        model: all
        showRandomAlbum: true
        available: visible && all.ready && all.albums > 0 && all.error === "" && !Library.busy
        filtered: find.typed.trim() !== "" || Library.extraFiltered
        scope: JSON.stringify([all.filter, all.order, all.group, all.filterContext])
        label: I18n.tr("Albums", I18n.rev)
    }

    AlbumGrid {
        id: grid
        objectName: "albumsPageGrid"
        visible: all.ready && all.error === ""
        anchors.top: actions.bottom
        anchors.topMargin: Metrics.gap12
        anchors.bottom: parent.bottom
        x: head.x
        width: head.width
        bottomInset: Metrics.contentBottom
        list: page.rows
        listColumns: page.listColumns
        round: page.about.round === true
        model: all
        onOpen: (albumId) => Navigation.go("album", albumId)
    }

    SourceState {
        anchors.centerIn: grid
        visible: page.source !== "" && all.albums === 0 && all.error === ""
        source: page.source
        about: page.about
    }
    ShelfSkeleton {
        objectName: "albumsPageLoading"
        anchors.fill: grid
        visible: all.error === "" && (!all.ready || (all.albums === 0 && page.about.loading === true))
        round: page.about.round === true
        tracks: page.rows
        oneRow: false
        count: page.rows ? Math.ceil(grid.height / Metrics.rowRich)
            : grid.columns * Math.ceil(grid.height / Math.max(1, grid.rowHeight))
    }
    Column {
        objectName:"albumsPageMessage"; anchors.centerIn:grid; width:Math.min(grid.width,Metrics.settingsMaxWidth); spacing:Metrics.gap12
        visible:all.error !== ""
        Text { width:parent.width; horizontalAlignment:Text.AlignHCenter; wrapMode:Text.WrapAtWordBoundaryOrAnywhere; textFormat:Text.PlainText; text:all.error; font.pointSize:Type.body; color:Theme.color.textSecondary }
        PillButton { objectName:"albumsPageRetry"; anchors.horizontalCenter:parent.horizontalCenter; text:I18n.tr("Retry",I18n.rev); onClicked:all.retry() }
    }
}
