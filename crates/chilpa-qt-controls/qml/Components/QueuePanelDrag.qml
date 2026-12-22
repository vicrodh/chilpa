import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"

// Drag-and-drop reordering over the side queue list: captures left presses on
// movable rows so the list does not scroll instead of dragging, while leaving
// wheel scrolling, the playing row, trailing actions and right clicks alone.
MouseArea {
    id: dragArea

    required property ListView rows
    required property var model
    property bool reorderable: true

    signal playRequested(int row)

    property int pressedRow: -1
    property real pressedY: 0
    property bool dragging: false
    property bool dropped: false
    property string dragTitle: ""
    property string dragDetail: ""

    readonly property int dropRow: dragging && mouseX >= 0 && mouseX <= width ? targetAt(mouseY) : -1
    readonly property bool dropAfter: dropRow > pressedRow

    acceptedButtons: Qt.LeftButton
    hoverEnabled: false
    preventStealing: pressedRow >= 0
    cursorShape: dragging ? Qt.ClosedHandCursor : Qt.PointingHandCursor
    onWheel: (wheel) => wheel.accepted = false

    function firstMovable() {
        const playing = model && typeof model.playingRow === "function" ? model.playingRow() : -1
        if (playing >= 0) return playing + 1
        const head = rows.itemAtIndex(0)
        return head && head.playing ? 1 : 0
    }

    function rowAt(y) {
        return rows.indexAt(Metrics.gap4, y + rows.contentY)
    }

    function targetAt(y) {
        const total = rows.count
        const first = firstMovable()
        if (total <= first) return -1
        const contentY = y + rows.contentY
        let row = rows.indexAt(Metrics.gap4, contentY)
        if (row < 0) {
            const top = rows.itemAtIndex(first)
            if (top && contentY <= top.y) return first
            return contentY < rows.contentHeight / 2 ? first : total - 1
        }
        return Math.max(first, Math.min(total - 1, row))
    }

    function onTrailingAction(item, x) {
        return x >= item.x + item.width - Metrics.queueMore - Metrics.gap8
    }

    onPressed: (mouse) => {
        dropped = false
        pressedRow = -1
        dragging = false
        if (!reorderable) { mouse.accepted = false; return }
        const row = rowAt(mouse.y)
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        if (!item || item.playing || onTrailingAction(item, mouse.x)) {
            mouse.accepted = false
            return
        }
        pressedRow = row
        pressedY = mouse.y
        dragTitle = item.title || ""
        dragDetail = item.artist || ""
    }

    onPositionChanged: (mouse) => {
        if (pressedRow >= 0 && Math.abs(mouse.y - pressedY) > Qt.styleHints.startDragDistance)
            dragging = true
    }

    onReleased: (mouse) => {
        dropped = dragging
        if (dragging && pressedRow >= 0 && mouse.x >= 0 && mouse.x <= width) {
            const target = targetAt(mouse.y)
            if (target >= 0 && target !== pressedRow)
                model.moveInPlaylistTo(pressedRow, target)
        }
        pressedRow = -1
        dragging = false
    }

    onCanceled: {
        pressedRow = -1
        dragging = false
    }

    onDoubleClicked: (mouse) => {
        if (dropped) return
        const row = rowAt(mouse.y)
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        if (item && !onTrailingAction(item, mouse.x))
            playRequested(row)
    }

    Rectangle {
        objectName: "queueDropLine"
        readonly property Item target: dragArea.dropRow >= 0 && dragArea.dropRow !== dragArea.pressedRow
            ? dragArea.rows.itemAtIndex(dragArea.dropRow) : null
        visible: !!target
        x: Metrics.gap4
        y: target ? target.y - dragArea.rows.contentY + (dragArea.dropAfter ? target.height : 0) - height / 2 : 0
        z: 4
        width: dragArea.width - Metrics.gap4
        height: Metrics.gap2
        radius: Metrics.gap2
        color: Theme.color.accent
    }

    DragGhost {
        objectName: "queueDragGhost"
        visible: dragArea.dragging
        source: dragArea
        at: Qt.point(dragArea.mouseX, dragArea.mouseY)
        count: 1
        title: dragArea.dragTitle
        detail: dragArea.dragDetail
    }
}
