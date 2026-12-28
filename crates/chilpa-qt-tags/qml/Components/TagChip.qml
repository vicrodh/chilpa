import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A tag as a pill: its group's dot, its name, and a cross to take it off.
// A word to put on is drawn hollow, in the moods' color, with a plus.
Rectangle {
    id: chip
    property string label
    property string group: "mine"
    property string detail
    property bool removable: true
    property bool suggestion: false
    // A record's tag in its header: 22 high with a small label, white over
    // the cover's darkened field when `contrasted`, as the header around it.
    property bool compact: false
    property bool contrasted: false
    readonly property int pad: compact ? Metrics.gap8 : Metrics.gap10
    signal removed()
    signal taken()

    implicitWidth: line.implicitWidth + chip.pad + (removable || suggestion ? Metrics.gap2 : chip.pad) // derived: padding, less beside the button
    implicitHeight: compact ? Metrics.chipCompact : Metrics.chipHeight
    radius: height / 2 // derived: a round pill
    color: suggestion ? "transparent" : contrasted ? Theme.color.backdropFill : compact ? Theme.color.fillField : Theme.color.stateSelected
    border.color: suggestion ? TagsTheme.mood : "transparent"

    Row {
        id: line
        x: chip.pad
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
            color: chip.suggestion ? TagsTheme.mood : chip.contrasted ? Theme.color.backdropText : Theme.color.textPrimary
            // The label size in pixels when compact; the editor's chips keep theirs.
            font.pixelSize: chip.compact ? Type.label / Type.pointsPerPixel : Type.meta
            font.weight: Type.medium
        }
        Text {
            visible: chip.detail !== ""
            anchors.verticalCenter: parent.verticalCenter
            text: chip.detail
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
        }
        ToolButton {
            objectName: "tagChipButton"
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
