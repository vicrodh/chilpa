import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/smart/lists/qml/Theme"
import "../Theme/MixtapeOrder.js" as MixtapeOrder

// The collections in the sidebar, above the playlists: those the listener
// did not hide, in the listener's own order. It takes no room while there
// are none, folds to its label and scrolls past a few, as the smart
// playlists beside it.
Column {
    id: block
    objectName: "mixtapeBlock"
    property string query: ""
    // The height of what it shares with other lists: it takes a part of it.
    property real room: Infinity
    // What those others have no use for, which it may take whole.
    property real spare: 0
    signal listOpened()

    // Read as it comes and when one is written, and not otherwise. What could
    // not be read again leaves what was there: the page says why.
    property var all: []
    property bool unread: false
    function read() {
        const said = JSON.parse(Mixtapes.catalog(Mixtapes.rev) || "{}")
        unread = !!said.error
        if (!unread) all = said.collections || []
    }
    Component.onCompleted: read()
    Connections { target: Mixtapes; function onRevChanged() { block.read() } }
    // The sidebar can come before the library does, while an update of it
    // runs: no collection is written then, and only the library says it ended.
    Connections { target: Library; function onRevChanged() { if (block.unread) block.read() } }

    readonly property var listed: all.filter(mixtape => mixtape.visible)
    readonly property var shown: {
        const words = query.split(/\s+/).filter(word => word !== "").map(MixtapeOrder.letters)
        return words.length === 0 ? listed : listed.filter(mixtape => words.every(word => MixtapeOrder.letters(mixtape.name).includes(word)))
    }
    property bool folded: SettingsModel.kept("ui.collections.sidebarCollapsed") === "true"
    function fold() { folded = !folded; SettingsModel.keep("ui.collections.sidebarCollapsed", String(folded)) }

    // Where the menu can move one to. Those hidden are out of sight here, and
    // it goes past them: a move behind one of them would seem to do nothing.
    function place(mixtape) {
        if (shown.length !== listed.length) return undefined
        const at = id => all.findIndex(one => one.id === id), here = listed.findIndex(one => one.id === mixtape.id)
        const step = other => other ? at(other.id) - at(mixtape.id) : 0
        const up = step(listed[here - 1]), down = step(listed[here + 1])
        return { first: up === 0, last: down === 0, up: up, down: down }
    }

    visible: shown.length > 0
    spacing: Metrics.gap2
    KeyedModel { id: rows; items: block.folded ? [] : block.shown }

    Item {
        id: label
        width: parent.width
        height: Metrics.button24
        MixtapeMenu { id: actions; onPageOpened: block.listOpened() }
        Text {
            x: Metrics.navItemPadding
            anchors.verticalCenter: parent.verticalCenter
            width: foldButton.x - x
            text: I18n.tr("Collections", I18n.rev)
            elide: Text.ElideRight
            font.pointSize: Type.small
            font.weight: Type.semibold
            color: Theme.color.textTertiary
        }
        IconButton {
            id: foldButton
            objectName: "mixtapesFold"
            anchors.right: parent.right
            size: Metrics.button24
            glyph: block.folded ? Icons.chevronRight : Icons.chevronDown
            tip: block.folded ? I18n.tr("Expand", I18n.rev) : I18n.tr("Collapse", I18n.rev)
            onClicked: block.fold()
        }
    }
    ListView {
        id: view
        objectName: "mixtapeRows"
        visible: !block.folded
        width: parent.width
        readonly property real fit: Math.floor((Math.max(block.room * SmartTheme.sidebarShare, block.spare - Metrics.gap6 * 2) - Metrics.button24) / Metrics.playlistRowHeight) // derived: the rows in its part of the room, which may have no end
        height: Metrics.playlistRowHeight * Math.max(1, Math.min(fit, block.shown.length, SmartTheme.sidebarRows)) // derived: a few whole rows
        clip: true
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        model: rows
        readonly property int barStrip: Metrics.scrollbarWidth + Metrics.gap4 // derived: the bar and a margin
        ScrollBar.vertical: ViewportScrollBar { gutter: -view.barStrip / 2 } // derived: the middle of the strip
        delegate: MixtapeSidebarRow {
            id: line
            required property var entry
            required property int index
            objectName: "mixtapeRow"
            width: ListView.view.width - view.barStrip
            rowIndex: index
            name: entry.name
            active: Navigation.screen === "collection" && Navigation.routeId === entry.id
            onOpened: { Navigation.go("collection", entry.id); block.listOpened() }
            onMenuAsked: (x, y) => { const at = line.mapToItem(label, x, y); actions.show(entry, at.x, at.y, block.place(entry)) }
        }
    }
    Item { width: 1; height: Metrics.gap4 }
}
