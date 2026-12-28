import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// What a card of MixtapeCards has over a playlist's: what it says to a screen
// reader, the ring of the keys, why it is dimmed, and the check of those
// chosen.
Item {
    id: over
    objectName: "mixtapeCardOver"
    // The grid and the card in it; the entry and its place are the card's.
    property var view: null
    property var drawn: null
    property string why
    readonly property bool selecting: view?.selecting === true
    readonly property bool chosen: selecting && view.picked[drawn.entry.id] === true
    anchors.fill: parent

    Accessible.role: Accessible.Button
    Accessible.name: drawn ? [drawn.name, drawn.detail, why].filter(Boolean).join(", ") : ""
    Accessible.focusable: true
    Accessible.focused: drawn?.activeFocus === true
    Accessible.checkable: selecting
    Accessible.checked: chosen
    Accessible.onPressAction: take(Qt.NoModifier)
    function take(modifiers) { view.currentIndex = drawn.index; view.opened(drawn.entry, drawn.index, modifiers) }

    HoverHandler { enabled: over.why !== ""; onHoveredChanged: hovered ? TipState.show(over.why, over, over.drawn.entry.id) : TipState.hide(over) }
    // While they are chosen the whole card is one thing to press, and a key
    // held with a click begins to choose.
    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onPressed: mouse => mouse.accepted = over.selecting || (mouse.modifiers & (Qt.ControlModifier | Qt.MetaModifier | Qt.ShiftModifier)) !== 0
        onClicked: mouse => over.take(mouse.modifiers)
    }
    Rectangle {
        visible: over.selecting
        x: Metrics.gap8; y: Metrics.gap8
        width: Metrics.button24; height: width
        radius: width / 2 // derived: a circle
        color: Theme.color.overlayButton
        Icon {
            objectName: "mixtapeCardCheck"
            anchors.centerIn: parent
            glyph: over.chosen ? Icons.circleCheckFilled : Icons.circle
            filled: over.chosen
            size: Metrics.iconMd
            color: over.chosen ? Theme.color.accent : Theme.color.overlayInk
        }
    }
    FocusRing { control: over.drawn; anchors.fill: parent; radius: Metrics.radiusCard; gap: Metrics.gap4 }
}
