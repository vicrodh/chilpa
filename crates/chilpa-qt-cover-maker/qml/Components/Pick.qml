import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// One choice among several, whatever it shows: the chosen one is outlined
// in the accent. Tab reaches it; Space and Enter pick it.
Rectangle {
    id: root
    property bool chosen: false
    property bool framed: true
    property string tip
    signal picked()

    radius: Metrics.radiusCard
    color: chosen && framed ? Theme.color.stateSelected : area.containsMouse && framed ? Theme.color.stateHover : "transparent"
    border.width: chosen && framed ? Metrics.focusRing : 0
    border.color: Theme.color.accent
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: tip
    Keys.onPressed: event => {
        if (event.isAutoRepeat || ![Qt.Key_Space, Qt.Key_Return, Qt.Key_Enter].includes(event.key)) return
        root.picked()
        event.accepted = true
    }
    FocusRing { z: 1; gap: root.chosen && root.framed ? Metrics.gap2 : 0 }
    MouseArea {
        id: area
        z: 1
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: root.picked()
        onContainsMouseChanged: containsMouse && root.tip !== "" ? TipState.show(root.tip, root) : TipState.hide(root)
    }
}
