import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A collection to add to, as a line of the picker: its cover, its name over
// how much it holds, and whether what is added is all there already. The
// first line is a new one, with no more than its name.
Item {
    id: line
    property string name
    property string detail
    property string own
    property var covers: []
    property int tint: 0
    property bool fresh: false
    property bool holds: false
    // The one the arrow keys are on.
    property bool current: false
    readonly property string kept: holds ? I18n.tr("Already added", I18n.rev) : ""
    signal chosen()
    implicitHeight: Metrics.deviceRowHeight
    Accessible.role: Accessible.Button
    Accessible.name: [name, detail, kept].filter(Boolean).join(", ")
    Accessible.focusable: true
    Accessible.focused: current
    Accessible.onPressAction: chosen()

    Rectangle {
        anchors.fill: parent
        radius: Metrics.radiusItem
        color: line.current ? Theme.color.stateSelected : hover.hovered ? Theme.color.stateHover : "transparent"
    }
    Rectangle {
        anchors.fill: art
        visible: line.fresh
        radius: Metrics.radiusRow
        color: Theme.color.fillField
        Icon { anchors.centerIn: parent; glyph: Icons.plus; size: Metrics.iconNav; color: Theme.color.accent }
    }
    MixtapeArt {
        id: art
        visible: !line.fresh
        x: Metrics.gap8
        anchors.verticalCenter: parent.verticalCenter
        width: Metrics.artRow; height: width // derived: a square
        own: line.own
        covers: line.covers
        tint: line.tint
    }
    Column {
        anchors.left: art.right
        anchors.leftMargin: Metrics.gap12
        anchors.right: line.holds ? check.left : parent.right
        anchors.rightMargin: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap2
        Text {
            objectName: "mixtapePickerRowName"
            width: parent.width
            text: line.name.replace(/\s+/g, " ")
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.body
            font.weight: line.fresh ? Type.semibold : Type.medium
            color: Theme.color.textPrimary
        }
        Text {
            visible: text !== ""
            width: parent.width
            text: [line.detail, line.kept].filter(Boolean).join(" · ")
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.small
            color: Theme.color.textTertiary
        }
    }
    Icon {
        id: check
        visible: line.holds
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        glyph: Icons.check
        size: Metrics.iconNav
        color: Theme.color.accent
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: line.chosen() }
}
