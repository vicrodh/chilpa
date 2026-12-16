import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// One of the manager's two chips, as QBZ draws them
// (views/BlacklistManagerView.qml, toggleChip and clearChip): an icon and a
// word on the raised surface, 34 high, 14 of padding at each side. The one
// that removes turns red under the pointer.
Item {
    id: chip
    property string glyph
    property string text
    property int glyphSize: BlacklistTheme.toggleGlyph
    property color tint: Theme.color.textTertiary
    property color ink: Theme.color.textTertiary
    property bool danger: false
    readonly property bool hovered: area.containsMouse
    signal clicked()

    implicitWidth: words.implicitWidth + Metrics.gap14 * 2 // derived: padding on both sides
    implicitHeight: BlacklistTheme.controls

    Rectangle {
        anchors.fill: parent
        radius: Metrics.radiusCard
        color: Theme.color.surfaceRaised
        visible: !(chip.danger && chip.hovered)
    }
    Rectangle {
        anchors.fill: parent
        radius: Metrics.radiusCard
        color: chip.danger ? Theme.color.statusNegative : Theme.color.stateHover
        opacity: chip.danger ? BlacklistTheme.dangerFill : 1
        visible: chip.hovered
    }
    Row {
        id: words
        x: Metrics.gap14
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap8
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            glyph: chip.glyph
            size: chip.glyphSize
            color: chip.tint
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: chip.text
            textFormat: Text.PlainText
            font.pointSize: Type.body
            color: chip.ink
        }
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: chip.clicked()
    }
}
