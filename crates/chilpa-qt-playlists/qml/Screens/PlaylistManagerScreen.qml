import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import app.chilpa.playlists
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/smart/lists/qml/Components" as Smart
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "../Components"
import "../Patterns"

// Searchable grid/list manager for playlist folders and playlists from every
// source. The virtual root owns every folder and every unfiled playlist.
// The importer is drawn here too, on its own route: the window's host gives
// the two one entry.
Item {
    id: page
    // The route this page was made for: "active\u001fscreen\u001fid\u001fkey".
    property string route
    readonly property bool importing: route.split("\u001f")[1] === "playlistImport"
    Loader { anchors.fill: parent; active: page.importing; sourceComponent: PlaylistImportView {} }
    // The grid or the list, each with a place of its own, and so a folder opened here.
    readonly property var scrollView: views.item
    readonly property string scrollScope: (grid ? "grid" : "list") + (folderId ? "\u001f" + folderId : "")

    property bool grid: true
    property int folderId: 0
    property string folderName: ""
    property var rows: []
    // Whose playlists it lists: every source's, "local" for the library's
    // own, or one plugin's. Kept between visits, as the Artists screen keeps
    // its own choice.
    property string source: SettingsModel.kept("ui.playlists.source") || ""
    property var sources: []
    readonly property var panels: JSON.parse(Sources.snapshot || "{}").panels || []
    // The music servers whose playlists are listed, by the source they carry.
    property var servers: ({})
    function sourceLabel(id) { return id === "local" ? "Chilpa" : (panels.find(panel => panel.id === id) || {}).name || (servers[id] || {}).name || id }
    onSourceChanged: reload()
    readonly property int folderCount: rows.filter(row => row.rowKind === 1).length
    readonly property int playlistCount: rows.length - folderCount
    PlaylistPicker { id: createPicker }

    // Whose a playlist is: the library's own wear Chilpa's mark, a source's its icon.
    function panelOf(source) { return panels.find(panel => panel.id === source) || ({}) }
    function iconOf(source) { return panelOf(source).icon_image || panelOf(source).icon || (servers[source] || {}).icon || "" }
    function originOf(row) { return row.rowKind === 1 ? ({}) : row.local ? ({chilpa: true}) : ({icon: iconOf(row.source)}) }
    function ownerOf(row) { return row.local ? "Chilpa" : panelOf(row.source).name || (servers[row.source] || {}).name || row.sourceName }
    function reload() {
        servers = JSON.parse(PlaylistManager.serversJson() || "{}")
        sources = JSON.parse(PlaylistManager.sourcesJson() || "[]")
        // A source no longer there lists every one, not nothing.
        const kept = source.split(",").filter(id => sources.indexOf(id) >= 0)
        const from = kept.join(",")
        const raw = JSON.parse(PlaylistManager.json(bar.query, bar.kind, from, bar.order, bar.ascending, folderId))
        const next = raw.map(entry => ({rowKind: entry.kind === "Folder" ? 1 : 0,
            entryId: entry.id, name: entry.name, source: entry.source, sourceName: entry.source_name,
            artwork: entry.artwork_path || "", covers: entry.covers || [], colorName: entry.color,
            tracks: entry.track_count, local: entry.local, writable: entry.writable === true, server: !!servers[entry.source],
            visibleInSidebar: entry.visible_sidebar, unsent: entry.unsent === true}))
        // Rows set again put the grid and the list back at their top: the same ones are not.
        if (JSON.stringify(next) !== JSON.stringify(rows)) rows = next
    }
    // A playlist changed underneath, as a cover that came in: its rows are read again where the
    // page was left, never at its top.
    function refresh() {
        const view = scrollView, at = view ? view.contentY - view.originY : 0
        reload()
        if (view && view === scrollView && Math.abs(view.contentY - view.originY - at) >= 0.5)
            view.contentY = view.originY + Math.min(at, Math.max(0, view.contentHeight - view.height + view.bottomMargin))
    }
    function enterFolder(id, name) { folderId = id; folderName = name; reload() }
    function leaveFolder() { folderId = 0; folderName = ""; reload() }
    function openPlaylist(id) {
        const window = page.Window.window
        if (typeof window?.deferNavigation === "function") window.deferNavigation(Playlists.open, id)
        else Playlists.open(id)
    }
    Component.onCompleted: reload()
    Connections { target: Playlists; function onRevChanged() { page.refresh() } }

    QtObject {
        id: playlistManager
        function folderColor(name) {
            return !SettingsModel.folderColors ? Theme.color.textSecondary
                : name === "positive" ? Theme.color.statusPositive
                : name === "warning" ? Theme.color.statusWarning
                : name === "negative" ? Theme.color.statusNegative
                : Theme.color.accent
        }
        function open(index) { const row = page.rows[index]; if (row.rowKind === 1) page.enterFolder(row.entryId, row.name); else page.openPlaylist(row.entryId) }
        function createFolder(name, color) { Playlists.createFolder(name, color) }
        function updateFolder(id, name, color) { Playlists.updateFolder(id, name, color) }
        function removeFolder(id) { Playlists.removeFolder(id) }
        function moveToFolder(id, folder) { Playlists.moveToFolder(id, folder) }
        function setVisible(id, visible) { Playlists.setVisible(id, visible) }
        function folderIds() { return JSON.parse(Playlists.catalogJson("")).folders.map(folder => folder.id) }
        function folderNames() { return JSON.parse(Playlists.catalogJson("")).folders.map(folder => folder.name) }
        function moveCustom(index, by) {
            const at = page.rows[index]
            if (at.rowKind === 1) return
            const ids = page.rows.filter(row => row.rowKind === 0).map(row => row.entryId)
            const from = ids.indexOf(at.entryId), to = from + by
            if (to < 0 || to >= ids.length) return
            const moved = ids.splice(from, 1)[0]; ids.splice(to, 0, moved)
            Playlists.setCustomOrder(JSON.stringify(ids))
        }
    }

    Column {
        id: head
        visible: !page.importing
        x: Metrics.contentX
        y: Metrics.contentTop
        width: parent.width - Metrics.contentHorizontalMargins
        spacing: Metrics.gap12

        Row {
            width: parent.width
            spacing: Metrics.gap8

            PillButton {
                visible: page.folderId > 0
                glyph: Icons.chevronLeft
                text: I18n.tr("Playlists", I18n.rev)
                onClicked: page.leaveFolder()
            }
            Text {
                objectName: "playlistManagerTitle"
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - tools.width - (page.folderId > 0 ? Metrics.playlistManagerBack : 0)
                text: page.folderId > 0 ? page.folderName : Prefs.sidebar.split(",").includes("playlistManager") ? I18n.tr("Playlists", I18n.rev) : I18n.tr("Playlist manager", I18n.rev)
                elide: Text.ElideRight
                font.pointSize: Type.title
                font.weight: Type.bold
                color: Theme.color.textPrimary
            }
            Row {
                id: tools
                spacing: Metrics.gap6
                PillButton {
                    glyph: Icons.plus
                    text: I18n.tr("New playlist", I18n.rev)
                    onClicked: createPicker.beginCreate()
                }
                PillButton {
                    objectName: "newSmartPlaylist"
                    glyph: Icons.adjustmentsHorizontal
                    text: I18n.tr("New smart playlist", I18n.rev)
                    onClicked: SmartLists.editAsked(0, "")
                }
                PillButton {
                    glyph: Icons.folderPlus
                    text: I18n.tr("New folder", I18n.rev)
                    onClicked: folderDialog.show(0, "", "accent")
                }
            }
        }

        PlaylistManagerTools {
            id: bar
            width: parent.width
            sources: page.sources
            source: page.source
            grid: page.grid
            sourceLabel: page.sourceLabel
            sourceIcon: (id) => page.iconOf(id)
            // A search, a kind, an order or a source the user picks is the page's answer: it ends a place on its way.
            onChanged: { Visit.moved(page.scrollView); page.reload() }
            onSourceChosen: (value) => {
                Visit.moved(page.scrollView)
                page.source = value
                SettingsModel.keep("ui.playlists.source", value)
            }
            onViewChosen: (grid) => page.grid = grid
        }

        // Lists that are their rules belong to no source and to no folder.
        Smart.SmartListBlock {
            width: parent.width
            // A folder holds none.
            query: page.folderId === 0 ? bar.query : "\u0000"
            everything: true
            keep: "ui.playlists.smartManagerCollapsed"
        }

        Text {
            text: I18n.trCount("{} folder", "{} folders", page.folderCount, I18n.rev)
                + " · " + I18n.trCount("{} playlist", "{} playlists", page.playlistCount, I18n.rev)
            font.pointSize: Type.meta
            color: Theme.color.textTertiary
        }
    }

    Loader {
        id: views
        active: !page.importing
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: head.bottom
        anchors.topMargin: Metrics.gap12
        anchors.bottom: parent.bottom
        sourceComponent: page.grid ? gridView : listView
    }

    // The grid draws each row as the cards of the rest of the app.
    Component {
        id: gridView
        GridView {
            leftMargin: Metrics.contentX
            rightMargin: Metrics.contentX
            bottomMargin: Metrics.contentBottom
            cellWidth: CardLayout.cardWidth + Metrics.gridGap
            cellHeight: CardLayout.cardHeight + Metrics.gridGap
            clip: true
            model: page.rows
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8; bottomClearance: Metrics.floatingPlayerClearance }
            delegate: PlaylistCard {
                id: card
                required property var modelData
                required property int index
                name: modelData.name
                folder: modelData.rowKind === 1
                detail: folder ? I18n.trCount("{} playlist", "{} playlists", modelData.tracks, I18n.rev)
                    : modelData.unsent ? I18n.trArgs("Pending: it will be sent to {} with its first tracks.", [page.ownerOf(modelData)], I18n.rev)
                    : page.ownerOf(modelData) + " · " + I18n.trCount("{} track", "{} tracks", modelData.tracks, I18n.rev)
                art: modelData.artwork
                covers: modelData.covers
                origin: page.originOf(modelData)
                folderColor: playlistManager.folderColor(modelData.colorName)
                onActivated: playlistManager.open(index)
                onPlayed: Playlists.play(modelData.entryId, false)
                onMenuAsked: (x, y) => rowMenu.show(Object.assign({index: index}, modelData), card, x, y)
            }
        }
    }

    Component {
        id: listView
        ListView {
            leftMargin: Metrics.contentX
            rightMargin: Metrics.contentX
            bottomMargin: Metrics.contentBottom
            spacing: Metrics.gap6
            clip: true
            model: page.rows
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8; bottomClearance: Metrics.floatingPlayerClearance }
            delegate: PlaylistManagerRow {
                id: line
                width: ListView.view.width - Metrics.contentHorizontalMargins
                panels: page.panels
                manager: playlistManager
                custom: bar.order === "custom"
                onMenuAsked: (x, y) => rowMenu.show(Object.assign({index: index}, page.rows[index]), line, x, y)
            }
        }
    }

    PlaylistManagerActions {
        id: rowMenu
        manager: playlistManager
        onEditFolder: (id, name, color) => folderDialog.show(id, name, color)
        onEditPlaylist: (id) => playlistEdit.show(id)
        onEditSource: (id) => sourceEditor.begin(JSON.parse(Sources.cardPage(id, Library.remoteRev) || "{}"), "update")
    }
    SourcePlaylistEditor { id: sourceEditor; objectName: "sourcePlaylistEditor" }

    PlaylistFolderDialog { id: folderDialog }

    PlaylistEditDialog { id: playlistEdit }
}
