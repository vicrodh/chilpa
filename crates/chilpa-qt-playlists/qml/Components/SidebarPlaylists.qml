import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import app.chilpa.playlists

// The sidebar's playlists (design/02 2, item 6): the label with a button to
// make one, a filter, and the list, which scrolls in whatever height is
// left. A right click offers the playlist's menu; a double click renames it.
// Its chevron folds the whole section to its label and keeps it so, as
// QBZ's (Sidebar.qml:1571).
Item {
    id: section; objectName: "sidebarPlaylists"

    // The header's flyout shows the same section, which does not fold there.
    property bool collapsible: true
    // The least it needs open: its head and the filter under it, and with
    // collections above the playlists, a row of each list, filtered or not.
    readonly property real least: head.height + Metrics.gap6 + Metrics.playlistFilter + (mixtapes.holds ? (Metrics.button24 + Metrics.playlistRowHeight + Metrics.gap16) * (smart.item?.lists.some(list => list.visible) ? 2 : 1) + Metrics.gap6 + Metrics.playlistRowHeight : 0) // derived: the head, a gap and the filter, and each list with its label
    property bool folded: collapsible && SettingsModel.kept("ui.playlists.collapsed") === "true"
    function fold(value) { folded = value; SettingsModel.keep("ui.playlists.collapsed", String(value)) }
    function clearFilter() { filter.text = "" }
    signal playlistOpened()
    // What the smart playlists have to share, and what they and the
    // collections above them take of it.
    property real smartRoom: height
    readonly property real smartHeight: (smart.showing ? smart.height + Metrics.gap6 : 0) + mixtapes.taken // derived: the blocks and their gaps

    property string order: SettingsModel.kept("ui.playlists.order") || "name"
    property bool ascending: SettingsModel.kept("ui.playlists.ascending") !== "false"
    // A new order comes its own way round.
    function setOrder(value) { order = value; ascending = true; SettingsModel.keep("ui.playlists.order", value); SettingsModel.keep("ui.playlists.ascending", "true"); reload() }
    function reverseOrder() { ascending = !ascending; SettingsModel.keep("ui.playlists.ascending", String(ascending)); reload() }
    property var rows: []
    property bool grouped: false
    function setGrouped(value) { PlaylistManager.groupSources(value); reload() }
    // Whether folders are shown, or every playlist at one level.
    property bool folders: SettingsModel.kept("ui.playlists.folders") !== "false"
    function setFolders(value) { folders = value; SettingsModel.keep("ui.playlists.folders", String(value)); reload() }
    function beside(row, catalog) { return playlistTree.beside(row, catalog, folders, grouped) }
    PlaylistTree { id: playlistTree }
    KeyedModel { id: stableRows; items: section.rows }
    property alias expanded: playlistTree.expanded
    function toggleGroup(key) { playlistTree.toggleGroup(key); reload() }
    function reload() {
        const catalog = JSON.parse(Playlists.catalogJson(filter.text))
        grouped = catalog.group_sources === true
        rows = playlistTree.rows(catalog, order, ascending, filter.text, expanded, I18n.tr("Playlists", I18n.rev), !folders)
    }
    function toggleFolder(id) { expanded[id] = !expanded[id]; reload() }
    function openPlaylist(id) {
        const window = section.Window.window
        if (typeof window?.deferNavigation === "function") window.deferNavigation(Playlists.open, id)
        else Playlists.open(id)
        playlistOpened()
    }
    Component.onCompleted: reload()
    Connections { target: Library; function onRemoteRevChanged() { section.reload() } function onRevChanged() { section.reload() } }
    Connections { target: Playlists; function onRevChanged() { section.reload() } }
    Connections { target: Prefs; function onRevChanged() { section.reload() } }

    SidebarPlaylistsHead {
        id: head
        width: parent.width
        foldable: section.collapsible
        folded: section.folded
        onFold: (value) => section.fold(value)
        onOptions: (left, top) => actions.head(left, top)
    }

    TextField {
        id: filter
        visible: !section.folded
        anchors.top: head.bottom
        anchors.topMargin: Metrics.gap6
        width: parent.width
        height: Metrics.playlistFilter
        placeholder: I18n.tr("Filter playlists", I18n.rev)
        onTextChanged: section.reload()
        Keys.onEscapePressed: text = ""
    }

    SidebarMixtapes {
        id: mixtapes
        anchors.top: filter.bottom
        anchors.topMargin: Metrics.gap6
        visible: !section.folded
        query: filter.text
        // The smart playlists take from what is left of it, and the row kept
        // for the playlists is nobody else's.
        room: section.smartRoom - head.height - Metrics.playlistFilter - Metrics.gap6 * 3 - Metrics.playlistRowHeight // derived: without the head, the filter, their gaps and a playlist
        spare: smart.showing ? 0 : room - Metrics.playlistRowHeight * Math.max(0, section.rows.length - 1) // derived: what the other playlists do not need
        onListOpened: section.playlistOpened()
    }

    SidebarSmartLists {
        id: smart
        anchors.top: mixtapes.showing ? mixtapes.bottom : filter.bottom
        anchors.topMargin: Metrics.gap6
        width: parent.width
        visible: !section.folded
        query: filter.text
        room: mixtapes.showing ? mixtapes.room - mixtapes.taken : section.smartRoom
        onListOpened: section.playlistOpened()
    }

    ListView {
        id: view
        objectName: "sidebarPlaylistList"
        visible: !section.folded
        anchors.top: smart.showing ? smart.bottom : mixtapes.showing ? mixtapes.bottom : filter.bottom
        anchors.topMargin: Metrics.gap6
        anchors.bottom: parent.bottom
        width: parent.width
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        model: stableRows
        // The rows end before the bar's strip, so the bar never covers a
        // row's count or chevron; the bar sits in the middle of the strip.
        readonly property int barStrip: Metrics.scrollbarWidth + Metrics.gap4 // derived: the bar and a margin
        ScrollBar.vertical: ViewportScrollBar { objectName: "sidebarPlaylistScrollBar"; gutter: -view.barStrip / 2 } // derived: the middle of the strip

        delegate: Item {
            id: host
            required property int index
            required property var entry

            readonly property alias item: body.item
            readonly property real indent: Math.max(0, entry.depth || 0) * Metrics.playlistIndent
            width: ListView.view.width - view.barStrip
            height: Metrics.playlistRowHeight
            // ListView owns the host position; only its contents carry depth.
            Loader {
                id: body
                x: host.indent
                width: Math.max(0, host.width - x)
                height: host.height
                sourceComponent: host.entry.rowKind === 2 ? groupDelegate : host.entry.rowKind === 1 ? folderDelegate : playlistDelegate
            }
            Component {
                id: groupDelegate
                PlaylistGroupHeader {
                    width: body.width
                    height: host.height
                    title: host.entry.name
                    sourceName: host.entry.sourceName
                    sourceIcon: host.entry.sourceIcon
                    count: host.entry.tracks
                    expanded: host.entry.expanded
                    onToggled: section.toggleGroup(host.entry.expandKey)
                }
            }

            Component {
                id: folderDelegate
                PlaylistFolderRow {
                    width: body.width
                    index: host.index
                    folderId: host.entry.folderId
                    name: host.entry.name
                    tracks: host.entry.tracks
                    folderColor: host.entry.folderColor
                    sourceIcon: host.entry.sourceIcon
                    expanded: host.entry.expanded
                    onToggled: section.toggleFolder(host.entry.expandKey || folderId)
                    onMenu: (left, top) => {
                        if (host.entry.folderId < 0 && !host.entry.nativeRef) return
                        const at = mapToItem(section, left, top)
                        actions.row(host.entry, at.x, at.y)
                    }
                }
            }
            Component {
                id: playlistDelegate
                PlaylistRow {
                    id: row
                    width: body.width
                    index: host.index
                    playlistId: host.entry.playlistId
                    name: host.entry.name
                    tracks: host.entry.tracks
                    source: host.entry.source
                    sourceName: host.entry.sourceName
                    sourceIcon: host.entry.sourceIcon
                    showSourceBadge: host.entry.showSourceBadge
                    local: host.entry.local
                    artwork: host.entry.artwork
                    folderId: host.entry.folderId
                    visibleInSidebar: host.entry.visibleInSidebar
                    renamable: host.entry.server === true && host.entry.writable === true
                    unsent: host.entry.unsent === true
                    covers: host.entry.covers
                    dropping: drop.accepts && drop.playlistId === playlistId
                    active: Navigation.screen === (playlistId < 0 ? "album" : "playlist") && Navigation.routeId === playlistId
                    onOpened: section.openPlaylist(playlistId)
                    onMenu: (left, top) => {
                        const at = row.mapToItem(section, left, top)
                        actions.row(host.entry, at.x, at.y)
                    }
                    onRenamed: (text) => {
                        if (local || renamable)
                            Playlists.rename(playlistId, text)
                    }
                }
            }
        }
    }

    SidebarPlaylistDrop { id: drop; objectName: "sidebarPlaylistDrop"; anchors.fill: view; enabled: view.visible; rows: view }

    Text {
        visible: !section.folded && section.rows.length === 0 && filter.text === "" && y + implicitHeight <= section.height
        anchors.top: view.top
        anchors.topMargin: Metrics.gap4
        x: Metrics.navItemPadding
        width: parent.width - x
        wrapMode: Text.Wrap
        text: I18n.tr("No playlists yet.", I18n.rev)
        font.pointSize: Type.small
        color: Theme.color.textTertiary
    }

    SidebarPlaylistActions {
        id: actions
        objectName: "playlistActions"
        sidebar: section
        onCreatePlaylist: AddToPlaylist.show("[]")
    }
}
