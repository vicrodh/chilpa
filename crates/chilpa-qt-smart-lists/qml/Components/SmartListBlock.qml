import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The smart playlists above the ones made by hand, in the sidebar and in the
// playlist manager. It takes no room while there are none, folds to its
// label, and scrolls past a few. Only names and rules are read: nothing is
// run to draw it.
Column {
    id: block
    objectName: "smartListBlock"
    property string query: ""
    // The manager lists the hidden ones too, and has room for the rules.
    property bool everything: false
    // Where its fold is kept.
    property string keep: "ui.playlists.smartCollapsed"
    // The height of what it shares with other lists: it takes a part of it.
    property real room: Infinity
    readonly property int most: everything ? SmartTheme.managerRows : SmartTheme.sidebarRows
    signal listOpened()

    // Read again with the library, which is not there while it is upgraded;
    // the same answer leaves the rows as they are.
    readonly property string catalog: SmartLists.catalog(SmartLists.rev + I18n.rev + Library.rev)
    readonly property var lists: JSON.parse(catalog || "[]")
    readonly property var shown: {
        const words = query.toLocaleLowerCase().split(/\s+/).filter(word => word !== "")
        return lists.filter(list => (everything || list.visible) && words.every(word => list.name.toLocaleLowerCase().indexOf(word) >= 0))
    }
    property bool folded: SettingsModel.kept(keep) === "true"
    function fold() { folded = !folded; SettingsModel.keep(keep, String(folded)) }
    function said(list) { return list.error || list.rules.concat(list.bounds).join(" · ") }
    visible: shown.length > 0
    spacing: Metrics.gap2

    Item {
        id: label
        width: parent.width
        height: Metrics.button24
        SmartListMenu { id: actions }
        Text {
            x: Metrics.navItemPadding
            anchors.verticalCenter: parent.verticalCenter
            text: I18n.tr("Smart playlists", I18n.rev)
            font.pointSize: Type.small
            font.weight: Type.semibold
            color: Theme.color.textTertiary
        }
        IconButton {
            objectName: "smartListsFold"
            anchors.right: parent.right
            size: Metrics.button24
            glyph: block.folded ? Icons.chevronRight : Icons.chevronDown
            tip: block.folded ? I18n.tr("Expand", I18n.rev) : I18n.tr("Collapse", I18n.rev)
            onClicked: block.fold()
        }
    }
    ListView {
        id: rows
        objectName: "smartListRows"
        visible: !block.folded
        width: parent.width
        height: Math.max(Metrics.playlistRowHeight, Math.min(contentHeight, Metrics.playlistRowHeight * block.most, block.room * SmartTheme.sidebarShare - Metrics.button24)) // derived: a few rows, within the room given
        clip: true
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        model: block.folded ? [] : block.shown
        readonly property int barStrip: Metrics.scrollbarWidth + Metrics.gap4 // derived: the bar and a margin
        ScrollBar.vertical: ViewportScrollBar { gutter: -rows.barStrip / 2 } // derived: the middle of the strip
        delegate: SmartListRow {
            id: line
            required property var modelData
            required property int index
            objectName: "smartListRow"
            width: ListView.view.width - rows.barStrip
            rowIndex: index
            name: modelData.name
            detail: block.everything ? block.said(modelData) : ""
            hidden: !modelData.visible
            active: Navigation.screen === "smartPlaylist" && Navigation.routeId === modelData.id
            onOpened: { Navigation.go("smartPlaylist", modelData.id); block.listOpened() }
            onMenu: (left, top) => { const at = line.mapToItem(label, left, top); actions.show(modelData, at.x, at.y) }
        }
    }
    Item { width: 1; height: Metrics.gap4 }
}
