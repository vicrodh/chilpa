import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Where the queue panel takes tracks dragged from a list: between the two rows
// nearest the pointer, never before the one that plays. A queue narrowed by
// its search, or one that is not playing, has no place to show: they go where
// "Add to queue" puts them.
DropArea {
    id: drop

    required property ListView rows
    // The first row that can move (QueuePanelDrag).
    required property var firstMovable
    property bool ordered: true
    // The row boundary they would land on.
    property int to: -1

    keys: ["chilpa/tracks"]

    function boundaryAt(y) {
        if (!ordered) return -1
        const total = rows.count, first = Math.min(total, firstMovable()), at = y + rows.contentY
        const row = rows.indexAt(Metrics.gap4, at), item = row >= 0 ? rows.itemAtIndex(row) : null
        if (!item) { // over a section's name, or past the last row
            const head = rows.itemAtIndex(first)
            return head && at < head.y + head.height / 2 ? first : total
        }
        return Math.max(first, at > item.y + item.height / 2 ? row + 1 : row)
    }
    onEntered: (event) => to = boundaryAt(event.y)
    onPositionChanged: (event) => to = boundaryAt(event.y)
    onDropped: (event) => {
        event.accept(Qt.CopyAction)
        event.source.drag.queueAt(boundaryAt(event.y))
    }

    Rectangle {
        anchors.fill: parent
        visible: drop.containsDrag && (drop.rows.count === 0 || !drop.ordered)
        color: "transparent"
        radius: Metrics.radiusControl
        border.width: Metrics.gap2
        border.color: Theme.color.accent
    }
    Rectangle {
        objectName: "queueInsertLine"
        readonly property Item after: drop.to > 0 ? drop.rows.itemAtIndex(drop.to - 1) : null
        readonly property Item before: !after && drop.to >= 0 ? drop.rows.itemAtIndex(drop.to) : null
        visible: drop.containsDrag && (!!after || !!before)
        x: Metrics.gap4
        y: (after ? after.y + after.height : before ? before.y : 0) - drop.rows.contentY - height / 2 // derived: centred between the two rows
        width: drop.width - Metrics.gap4
        height: Metrics.gap2
        radius: Metrics.gap2
        color: Theme.color.accent
    }
}
