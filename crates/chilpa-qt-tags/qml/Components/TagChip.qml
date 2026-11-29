import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A tag as a pill: its group's dot, its name, and a cross to take it off.
// A suggestion is drawn hollow, in the analyzer's color, with a plus.
Rectangle {
    id: chip
    property string label
    property string group: "mine"
    property string detail
    property bool removable: true
    property bool suggestion: false
    signal removed()
    signal taken()

    implicitWidth: line.implicitWidth + Metrics.gap10 + (removable || suggestion ? Metrics.gap2 : Metrics.gap10) // derived: padding, less beside the button
    implicitHeight: Metrics.chipHeight
    radius: height / 2 // derived: a round pill
    color: suggestion ? "transparent" : Theme.color.stateSelected
    border.color: suggestion ? TagsTheme.mood : "transparent"

    Row {
        id: line
        x: Metrics.gap10
        height: parent.height
        spacing: Metrics.gap6
        Rectangle {
            visible: !chip.suggestion
            anchors.verticalCenter: parent.verticalCenter
            width: TagsTheme.dot
            height: TagsTheme.dot
            radius: TagsTheme.dot / 2 // derived: a round dot
            color: TagsTheme.of(chip.group)
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: chip.label
            color: chip.suggestion ? TagsTheme.mood : Theme.color.textPrimary
            font.pixelSize: Type.meta
            font.weight: Type.medium
        }
        Text {
            visible: chip.detail !== ""
            anchors.verticalCenter: parent.verticalCenter
            text: chip.detail
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
        }
        IconButton {
            visible: chip.removable || chip.suggestion
            anchors.verticalCenter: parent.verticalCenter
            tip: chip.suggestion ? I18n.trArgs("Add {}", [chip.label], I18n.rev) : I18n.trArgs("Take {} off", [chip.label], I18n.rev)
            glyph: chip.suggestion ? Icons.plus : Icons.x
            size: Metrics.button24
            round: true
            onClicked: chip.suggestion ? chip.taken() : chip.removed()
        }
    }
}
