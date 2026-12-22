import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Primitives"

// Tracks on their way to the queue or a playlist: one, several, and refused.
Column {
    id: gallery
    spacing: Metrics.contentX
    Item { id: one; width: Metrics.menuWidth; height: Metrics.rowRich; DragGhost { parent: one; title: "Different World"; detail: "Iron Maiden · A Matter Of Life And Death" } }
    Item { id: several; width: Metrics.menuWidth; height: Metrics.rowRich; DragGhost { parent: several; count: 3; title: "3 tracks" } }
    Item {
        id: refused
        width: Metrics.menuWidth
        height: Metrics.rowRich * 2 // derived: the ghost and its reason
        DragGhost { parent: refused; title: "Different World"; detail: "Iron Maiden"; refusal: "“Road music” cannot be changed." }
    }
    Item {
        width: Metrics.menuWidth
        height: Metrics.rowRich
        ListView { id: rows; anchors.fill: parent }
        QueueDropArea { anchors.fill: parent; rows: rows; firstMovable: () => 0 }
        TrackDrag { id: still }
        TrackDragArea { anchors.fill: parent; drag: still; row: 0; title: "Different World" }
        TrackDragOverlay { anchors.fill: parent; pointer: ({drag: still, dragging: false, dropRow: -1, pressedRow: -1, mouseX: 0, mouseY: 0}); rows: rows; cols: ({pad: 0}) }
    }
}
