import QtQuick

// The body of a row with presses of its own: its clicks, and the start of
// dragging its track when the list it is in has a TrackDrag.
// no cursor: the row gives it, busy or not
MouseArea {
    id: body

    property var drag: null
    property int row: -1
    property bool movable: true
    property string title
    property var about: []

    // A click that did not end a drag.
    signal tapped(var mouse)

    acceptedButtons: Qt.LeftButton | Qt.RightButton
    preventStealing: !!drag && drag.holding
    onPressed: (mouse) => {
        if (!drag) return
        drag.dropped = false
        if (mouse.button === Qt.LeftButton && movable) drag.press(row, mouse.x, mouse.y, title, about, 1)
    }
    onPositionChanged: (mouse) => {
        if (!drag) return
        drag.pointer = mapToItem(drag.area, mouse.x, mouse.y)
        drag.move(mouse.x, mouse.y)
    }
    onReleased: if (drag) drag.release(-1)
    onCanceled: if (drag) drag.reset()
    // The row went away under the pointer: nobody is left to let go of it.
    Component.onDestruction: if (drag && pressed) drag.reset()
    onClicked: (mouse) => { if (!drag || !drag.dropped) tapped(mouse) }
}
