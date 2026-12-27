import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What was just done to a mood, over the foot of its list so no row moves,
// with its way back while it has one.
Rectangle {
    id: line
    property string text
    property bool undoable: false
    signal undo()
    signal dismissed()

    visible: text !== ""
    height: Math.max(words.implicitHeight, tools.height) + Metrics.gap8 * 2 // derived: padding above and below
    radius: Metrics.radiusCard
    color: Theme.color.surfaceRaised
    border.width: 1
    border.color: Theme.color.strokeHairline
    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    // The rows under it take no press meant for it.
    MouseArea { anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.ArrowCursor }
    Text {
        id: words
        objectName: "undoText"
        anchors.left: parent.left
        anchors.leftMargin: Metrics.gap16
        anchors.right: tools.left
        anchors.rightMargin: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        text: line.text
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font.pointSize: Type.body
        color: Theme.color.textPrimary
    }
    Row {
        id: tools
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap8
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap4
        PillButton { objectName: "undoButton"; visible: line.undoable; text: I18n.tr("Undo", I18n.rev); onClicked: line.undo() }
        IconButton { objectName: "undoClose"; anchors.verticalCenter: parent.verticalCenter; round: true; glyph: Icons.x; tip: I18n.tr("Close", I18n.rev); onClicked: line.dismissed() }
    }
}
