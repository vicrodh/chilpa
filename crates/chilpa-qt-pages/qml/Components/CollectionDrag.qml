import QtQuick
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"

// A track of a collection dragged out: its row is prepared as its menu is, and
// what it carries is known when that answers.
Item {
    id: drag

    required property Item list
    required property var actions
    readonly property alias carry: carry

    TrackDrag {
        id: carry
        area: drag.list
        onLifted: drag.actions.requestAction(drag.list.entryAt(pressedRow, drag.list.collection.revision), "drag", 0, 0, false, pressedRow)
        onDraggingChanged: if (!dragging) drag.actions.endDrag()
    }
    Connections {
        target: drag.actions
        ignoreUnknownSignals: true
        function onCarried(model, row) {
            if (!carry.dragging) return
            carry.model = model
            carry.take(row)
        }
    }
    DragGhost {
        objectName: "collectionDragGhost"
        visible: carry.dragging
        source: drag.list
        at: carry.pointer
        title: carry.title
        detail: carry.detail
        drag: carry
        Component.onCompleted: carry.ghost = this
    }
}
