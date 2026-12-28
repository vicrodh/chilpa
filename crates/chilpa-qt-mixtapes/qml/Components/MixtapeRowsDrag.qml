import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"

// The left presses on a collection's rows: a click is the page's to
// understand, and where the rows may be moved a drag moves one. A press on a
// control of a row, or on the tracks it shows, goes through to them. Held at
// an edge, the list scrolls by itself.
MouseArea {
    id: drags
    required property ListView rows
    // They stand in the listener's own order, all of them.
    property bool movable: false
    // The second press of a double click is one more click, as when rows are
    // chosen; not when a click leads away.
    property bool repeats: false
    signal chosen(var entry, int index, int modifiers)
    signal dropped(var entry, int to)

    property var held: null
    property int from: -1
    property real pressedY: 0
    property bool dragging: false
    readonly property int target: dragging && mouseX >= 0 && mouseX <= width ? targetAt(mouseY) : -1

    acceptedButtons: Qt.LeftButton
    hoverEnabled: false
    preventStealing: movable && from >= 0
    // Until something is dragged the cursor is that of what is under it.
    cursorShape: dragging ? Qt.ClosedHandCursor : undefined
    onWheel: wheel => wheel.accepted = false

    function rowAt(y) { return rows.indexAt(Metrics.contentX, y + rows.contentY) }
    // Beyond the first or the last one, that one.
    function targetAt(y) {
        const row = rowAt(y)
        if (row >= 0) return row
        const first = rows.itemAtIndex(0)
        return first && y + rows.contentY < first.y ? 0 : rows.itemAtIndex(rows.count - 1) ? rows.count - 1 : -1
    }

    onPressed: mouse => {
        const index = rowAt(mouse.y), row = index >= 0 ? rows.itemAtIndex(index) : null
        const at = row ? mapToItem(row, mouse.x, mouse.y) : null
        if (!row || !row.takes(at.x, at.y)) { mouse.accepted = false; return }
        held = row.entry
        from = index
        pressedY = mouse.y
    }
    onPositionChanged: mouse => { if (movable && from >= 0 && Math.abs(mouse.y - pressedY) > Qt.styleHints.startDragDistance) dragging = true }
    onDoubleClicked: if (!repeats) letGo()
    onReleased: mouse => {
        if (from < 0) return
        const entry = held, to = target, was = from, moved = dragging
        letGo()
        if (!moved) { if (rowAt(mouse.y) === was) chosen(entry, was, mouse.modifiers) }
        else if (to >= 0 && to !== was) dropped(entry, to)
    }
    onCanceled: letGo()
    // Another order or a search under a drag: there is nowhere to drop it.
    onMovableChanged: if (!movable && dragging) letGo()
    function letGo() { held = null; from = -1; dragging = false }

    Timer {
        // How far past the edge says how fast.
        readonly property real speed: !drags.dragging ? 0
            : drags.mouseY < Metrics.rowPlaylist ? drags.mouseY - Metrics.rowPlaylist
            : Math.max(0, drags.mouseY - drags.height + Metrics.rowPlaylist + drags.rows.bottomMargin / 2) // derived: the player floats over the lower half of that margin
        running: speed !== 0
        repeat: true
        interval: 16
        onTriggered: {
            const least = drags.rows.originY, most = Math.max(least, least + drags.rows.contentHeight + drags.rows.bottomMargin - drags.rows.height)
            drags.rows.contentY = Math.max(least, Math.min(most, drags.rows.contentY + speed / 4))
        }
    }
    Rectangle {
        objectName: "mixtapeDropLine"
        readonly property Item over: drags.target >= 0 && drags.target !== drags.from ? drags.rows.itemAtIndex(drags.target) : null
        visible: !!over
        x: Metrics.contentX
        y: over ? over.y - drags.rows.contentY + (drags.target > drags.from ? over.height : 0) - height / 2 : 0
        z: 4
        width: Math.max(0, drags.width - Metrics.contentHorizontalMargins)
        height: Metrics.gap2
        radius: Metrics.gap2
        color: Theme.color.accent
    }
    DragGhost {
        objectName: "mixtapeDragGhost"
        visible: drags.dragging
        source: drags
        at: Qt.point(drags.mouseX, drags.mouseY)
        title: drags.held?.title || ""
        detail: drags.held?.artist || ""
    }
}
