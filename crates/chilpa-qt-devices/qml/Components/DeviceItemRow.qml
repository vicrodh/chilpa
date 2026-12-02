// hot-path: one per row of the player's list, recycled while it scrolls.
import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A row of what is on the player, in columns: a check for what another
// Chilpa or no Chilpa put there, the cover, the name with its mark when the
// player shows no cover, what it holds, where it came from and its size. A
// narrow window keeps the name and the size.
Item {
    id: row
    property var entry: ({})
    property int rowIndex: 0
    property bool busy: false
    property bool narrow: false
    // Files this computer synced leave from Sync, never from here, whatever the entry says.
    readonly property bool stageable: entry.stageable === true && entry.origin !== "this"
    readonly property bool openable: entry.open === true
    readonly property real originWidth: narrow ? 0 : DeviceLayout.originColumn
    readonly property real detailWidth: narrow ? 0 : Math.max(0, (width - lead.width - originWidth - DeviceLayout.sizeWidth) * 0.4) // derived: two fifths of the free width
    signal opened(string id)
    signal toggled(string id)
    height: DeviceLayout.lineHeight
    activeFocusOnTab: openable || stageable
    Accessible.role: Accessible.ListItem
    Accessible.name: (entry.origin_label || "") === "" ? (entry.title || "") : (entry.title || "") + ", " + entry.origin_label
    Accessible.checkable: stageable
    Accessible.checked: stageable && entry.checked === true
    Accessible.onPressAction: row.activate(false)
    Accessible.onToggleAction: row.activate(true)
    // Enter and the press action open; Space and the toggle action check. A row
    // that does only one of the two does it with any of them.
    function activate(check) {
        if (busy) return
        if (openable && !(check && stageable)) opened(entry.id)
        else if (stageable) toggled(entry.id)
    }
    Keys.onPressed: (event) => {
        if (event.isAutoRepeat || (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter)) return
        row.activate(event.key === Qt.Key_Space)
        event.accepted = true
    }

    ListRowSurface { anchors.fill: parent; rowIndex: row.rowIndex; selected: row.entry.checked === true; hovered: area.containsMouse }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        enabled: !row.busy
        cursorShape: row.openable || row.stageable ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: row.activate(false)
    }
    Row {
        id: lead
        height: parent.height
        Item {
            width: Metrics.button32
            height: parent.height
            Icon { objectName: "deviceRowCheck"; anchors.centerIn: parent; visible: row.stageable; glyph: row.entry.checked === true ? Icons.circleCheckFilled : Icons.circle; filled: row.entry.checked === true; size: Metrics.iconMd; color: row.entry.checked === true ? Theme.color.accent : Theme.color.textSecondary }
            MouseArea { anchors.fill: parent; enabled: !row.busy && row.stageable; cursorShape: Qt.PointingHandCursor; onClicked: row.toggled(row.entry.id) }
        }
        Item {
            width: DeviceLayout.listArt + Metrics.gap8
            height: parent.height
            ArtTile { anchors.verticalCenter: parent.verticalCenter; width: DeviceLayout.listArt; height: DeviceLayout.listArt; radius: Metrics.radiusArtSmall; source: row.entry.cover === "none" ? "" : row.entry.art || ""; fallbackGlyph: DeviceLayout.glyph(row.entry.kind) }
        }
    }
    Row {
        x: lead.width
        width: Math.max(0, row.width - x - row.detailWidth - row.originWidth - DeviceLayout.sizeWidth)
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap8
        Text { width: Math.max(0, Math.min(implicitWidth, parent.width - (bare.visible ? bare.implicitWidth + parent.spacing : 0))); anchors.verticalCenter: parent.verticalCenter; text: row.entry.title || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; font.weight: Type.medium; color: Theme.color.textPrimary }
        OriginTag { id: bare; objectName: "deviceRowNoCover"; anchors.verticalCenter: parent.verticalCenter; tag: row.entry.cover === "none" ? I18n.tr("No cover on the player", I18n.rev) : "" }
    }
    Text { x: row.width - DeviceLayout.sizeWidth - row.originWidth - row.detailWidth; width: row.detailWidth; visible: width > 0; anchors.verticalCenter: parent.verticalCenter; text: row.entry.detail || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; color: Theme.color.textSecondary }
    Text { objectName: "deviceRowOrigin"; x: row.width - DeviceLayout.sizeWidth - row.originWidth; width: row.originWidth; visible: width > 0; anchors.verticalCenter: parent.verticalCenter; text: row.entry.origin_label || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; color: Theme.color.textSecondary }
    Text {
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap8
        anchors.verticalCenter: parent.verticalCenter
        text: row.entry.size || ""
        font.pointSize: Type.row
        font.features: { "tnum": 1 }
        color: Theme.color.textSecondary
    }
    FocusRing { control: row }
}
