import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The place of a work whose row is still being read: its cover, its name and
// the column after it. Nothing is made for a row that is already here.
Loader {
    id: skeleton
    property real inset: Metrics.gap12
    property real coverSize: Metrics.artRow
    property real nameWidth: width
    property real creditWidth: 0

    component Bar: Rectangle { height: Metrics.gap10; radius: Metrics.gap4; color: Theme.color.stateHover }
    sourceComponent: Item {
        objectName: "discoveryWorkWaiting"
        Rectangle {
            x: skeleton.inset
            anchors.verticalCenter: parent.verticalCenter
            width: skeleton.coverSize; height: width
            radius: Metrics.radiusRow
            color: Theme.color.stateHover
        }
        Column {
            id: names
            readonly property real room: Math.max(0, skeleton.nameWidth - x - skeleton.inset)
            x: skeleton.inset * 2 + skeleton.coverSize // derived: after the cover, as the name is
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap8
            Bar { width: names.room * 0.65 }
            Bar { width: names.room * 0.4 }
        }
        Bar {
            visible: skeleton.creditWidth > 0
            x: skeleton.nameWidth + skeleton.inset
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(0, skeleton.creditWidth - skeleton.inset * 2) * 0.5 // derived: half of the column inside its insets
        }
    }
}
