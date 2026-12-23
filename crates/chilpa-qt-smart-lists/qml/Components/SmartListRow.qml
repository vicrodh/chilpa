import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A smart playlist in a list of them, as tall as the sidebar's playlists:
// its icon, its name and, where there is room, its rules.
Item {
    id: row
    property int rowIndex: 0
    property string name
    property string detail
    property bool active: false
    property bool hidden: false
    signal opened()
    signal menu(real x, real y)
    implicitHeight: Metrics.playlistRowHeight
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: name
    Accessible.onPressAction: opened()
    Keys.onSpacePressed: opened()
    Keys.onReturnPressed: opened()
    Keys.onMenuPressed: menu(width / 2, height / 2) // derived: from its middle

    ListRowSurface { anchors.fill: parent; rowIndex: row.rowIndex; radius: Metrics.radiusControl; selected: row.active; hovered: hover.hovered || row.activeFocus }
    Icon {
        id: icon
        x: Metrics.navItemPadding
        anchors.verticalCenter: parent.verticalCenter
        glyph: Icons.adjustmentsHorizontal
        size: Metrics.iconMd
        color: Theme.color.textSecondary
    }
    Text {
        id: title
        objectName: "smartListTitle"
        anchors.left: icon.right
        anchors.leftMargin: Metrics.navItemPadding
        anchors.verticalCenter: parent.verticalCenter
        width: Math.min(implicitWidth, row.width - x - Metrics.navItemPadding)
        text: row.name
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: Type.small
        font.weight: row.active ? Type.semibold : Type.regular
        color: row.hidden ? Theme.color.textTertiary : Theme.color.textPrimary
    }
    Text {
        visible: row.detail !== ""
        anchors.left: title.right
        anchors.leftMargin: Metrics.gap12
        anchors.right: parent.right
        anchors.rightMargin: Metrics.navItemPadding
        anchors.verticalCenter: parent.verticalCenter
        text: row.detail
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: Type.small
        color: Theme.color.textTertiary
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onTapped: (point, button) => button === Qt.RightButton ? row.menu(point.position.x, point.position.y) : row.opened()
    }
}
