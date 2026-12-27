import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A collection as a line of the page's list, as tall as a playlist's in its
// manager: the cover, the name over what it holds and what it says of itself,
// and under the pointer play and its menu. The grid draws the same ones as
// cards (PlaylistCard).
Item {
    id: line
    property var mixtape: ({})
    property int rowIndex: 0
    readonly property bool pointed: hover.hovered || activeFocus
    signal opened()
    signal played()
    signal menuAsked(real x, real y)
    implicitHeight: Metrics.playlistManagerListRow
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: mixtape.name || ""
    Accessible.onPressAction: opened()
    Keys.onSpacePressed: opened()
    Keys.onReturnPressed: opened()
    Keys.onEnterPressed: opened()
    Keys.onMenuPressed: menuAsked(width / 2, height / 2) // derived: from its middle

    ListRowSurface { anchors.fill: parent; rowIndex: line.rowIndex; radius: Metrics.radiusCard; hovered: line.pointed }
    MixtapeArt {
        id: art
        x: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        width: Metrics.playlistManagerListRow - Metrics.gap8 * 2; height: width // derived: a gap above and below
        own: line.mixtape.cover || ""
        covers: line.mixtape.covers || []
        tint: line.rowIndex
    }
    Column {
        anchors.left: art.right
        anchors.leftMargin: Metrics.gap12
        anchors.right: controls.left
        anchors.rightMargin: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap2
        Text {
            objectName: "mixtapeLineName"
            width: parent.width
            text: line.mixtape.name || ""
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.body
            font.weight: Type.semibold
            color: Theme.color.textPrimary
        }
        Text {
            width: parent.width
            // A description of several lines is told in one.
            text: [line.mixtape.counted, (line.mixtape.description || "").replace(/\s+/g, " ")].filter(Boolean).join(" · ")
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.small
            color: Theme.color.textTertiary
        }
    }
    Row {
        id: controls
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap8
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap2
        IconButton {
            objectName: "mixtapeLinePlay"
            visible: line.pointed && (line.mixtape.count || 0) > 0
            size: Metrics.button24
            glyph: Icons.playerPlayFilled
            filled: true
            tip: I18n.tr("Play", I18n.rev)
            onClicked: line.played()
        }
        IconButton {
            id: more
            objectName: "mixtapeLineMore"
            size: Metrics.button24
            glyph: Icons.dotsVertical
            tip: I18n.tr("More actions", I18n.rev)
            onClicked: { const at = more.mapToItem(line, more.width - Metrics.menuWidth, more.height + Metrics.gap4); line.menuAsked(at.x, at.y) }
        }
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onTapped: (point, button) => button === Qt.RightButton ? line.menuAsked(point.position.x, point.position.y) : line.opened()
    }
}
