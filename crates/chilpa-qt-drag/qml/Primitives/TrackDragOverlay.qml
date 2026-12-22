import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Over a list whose tracks are dragged: the ghost, and the line where a list
// kept in its own order would take them.
Item {
    id: overlay
    required property var pointer
    required property var rows
    required property var cols // with the rows, nothing in a sample
    // How many are dragged, in words, when more than one is.
    property string several
    Rectangle {
        objectName: "dropLine"
        readonly property Item target: overlay.rows && overlay.pointer.dropRow >= 0 && overlay.pointer.dropRow !== overlay.pointer.pressedRow ? overlay.rows.itemAtIndex(overlay.pointer.dropRow) : null
        visible: !!target && !target.header
        readonly property real pad: overlay.cols ? overlay.cols.pad : 0
        x: pad
        y: (overlay.rows ? overlay.rows.y : 0) + (target ? target.y - overlay.rows.contentY + (overlay.pointer.dropAfter ? target.height : 0) : 0) - height / 2
        z: 4
        width: overlay.width - pad * 2 // derived: padding on both sides
        height: Metrics.gap2
        radius: Metrics.gap2
        color: Theme.color.accent
    }
    DragGhost {
        objectName: "dragGhost"
        visible: overlay.pointer.dragging
        source: overlay.pointer
        at: Qt.point(overlay.pointer.mouseX, overlay.pointer.mouseY)
        count: overlay.pointer.drag.count
        title: overlay.pointer.drag.count > 1 ? overlay.several : overlay.pointer.drag.title
        detail: overlay.pointer.drag.detail
        drag: overlay.pointer.drag
        Component.onCompleted: overlay.pointer.drag.ghost = this
    }
}
