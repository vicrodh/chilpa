import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A work under an instrument: its play button, and "Composer • Work" on up
// to two lines, which opens it.
Item {
    id: cell
    property var entry: ({})
    readonly property string line: [(entry.composers || []).join(", "), entry.name || ""].filter(part => part !== "").join(" • ")
    signal played()
    signal opened()

    IconButton {
        id: play
        objectName: "playWork"
        anchors.verticalCenter: parent.verticalCenter
        round: true
        size: Metrics.overlayPlay
        glyph: Icons.playerPlayFilled
        filled: true
        tone: "primary"
        tip: I18n.tr("Play", I18n.rev)
        onClicked: cell.played()
    }
    Button {
        id: open
        objectName: "openWork"
        anchors.left: play.right
        anchors.leftMargin: Metrics.gap4
        anchors.right: parent.right
        height: parent.height
        leftPadding: Metrics.gap8
        rightPadding: Metrics.gap8
        hoverEnabled: true
        Accessible.name: cell.line
        Keys.onReturnPressed: clicked()
        Keys.onEnterPressed: clicked()
        HoverHandler { cursorShape: Qt.PointingHandCursor }
        onClicked: cell.opened()
        background: Rectangle {
            radius: Metrics.radiusControl
            color: open.down ? Theme.color.stateSelected : open.hovered ? Theme.color.stateHover : "transparent"
            FocusRing { control: parent; visible: open.visualFocus }
        }
        contentItem: Text {
            text: cell.line
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            maximumLineCount: 2
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
            font.pointSize: Type.body
            color: Theme.color.textPrimary
        }
    }
}
