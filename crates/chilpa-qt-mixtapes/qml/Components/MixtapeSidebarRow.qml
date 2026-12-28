import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A collection in the sidebar, as tall as its playlists: the icon every
// collection has and its name.
Item {
    id: row
    property int rowIndex: 0
    property string name
    property bool active: false
    signal opened()
    signal menuAsked(real x, real y)
    implicitHeight: Metrics.playlistRowHeight
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: name
    Accessible.onPressAction: opened()
    Keys.onSpacePressed: opened()
    Keys.onReturnPressed: opened()
    Keys.onEnterPressed: opened()
    Keys.onMenuPressed: menuAsked(width / 2, height / 2) // derived: from its middle

    ListRowSurface { anchors.fill: parent; rowIndex: row.rowIndex; radius: Metrics.radiusControl; selected: row.active; hovered: hover.hovered || row.activeFocus }
    Icon {
        id: icon
        x: Metrics.navItemPadding
        anchors.verticalCenter: parent.verticalCenter
        glyph: Icons.stack2
        size: Metrics.iconMd
        color: Theme.color.textSecondary
    }
    Text {
        objectName: "mixtapeRowName"
        anchors.left: icon.right
        anchors.leftMargin: Metrics.navItemPadding
        anchors.right: parent.right
        anchors.rightMargin: Metrics.navItemPadding
        anchors.verticalCenter: parent.verticalCenter
        text: row.name
        textFormat: Text.PlainText
        elide: Text.ElideRight
        maximumLineCount: 1
        font.pointSize: Type.small
        font.weight: row.active ? Type.semibold : Type.regular
        color: Theme.color.textPrimary
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onTapped: (point, button) => button === Qt.RightButton ? row.menuAsked(point.position.x, point.position.y) : row.opened()
    }
}
