import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What floats over the end of a collection's page: a line, and what can be
// done about it.
Item {
    id: bar
    property string text
    property real maximumWidth: Infinity
    default property alias actions: row.data
    implicitWidth: Math.min(maximumWidth, said.implicitWidth + Metrics.gap10 + row.implicitWidth + Metrics.selectionHorizontalPadding)
    implicitHeight: Metrics.selectionBarHeight
    width: implicitWidth
    height: implicitHeight

    // no cursor: it only keeps the presses from the rows below
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onWheel: wheel => wheel.accepted = false }
    Shadow {
        anchors.fill: panel
        radius: panel.radius
        offset.y: Metrics.shadowElevatedY
        blur: Metrics.shadowElevatedBlur
        color: Theme.color.shadowElevated
    }
    Rectangle {
        id: panel
        anchors.fill: parent
        radius: Metrics.radiusPanel
        color: Theme.color.surfaceRaised
        Edge {}
    }
    Text {
        id: said
        objectName: "mixtapeBarText"
        anchors.left: parent.left
        anchors.leftMargin: Metrics.selectionHorizontalPadding / 2 // derived: half on each side
        anchors.right: row.left
        anchors.rightMargin: Metrics.gap10
        anchors.verticalCenter: parent.verticalCenter
        text: bar.text
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: Type.body
        font.weight: Type.semibold
        color: Theme.color.textPrimary
    }
    Row {
        id: row
        anchors.right: parent.right
        anchors.rightMargin: Metrics.selectionHorizontalPadding / 2 // derived: half on each side
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap6
    }
}
