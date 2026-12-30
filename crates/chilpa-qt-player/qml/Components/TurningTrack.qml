import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The words of what plays. When the track changes, the ones that were there
// leave to one side while the new ones, which are the live ones, come in from
// the other. What leaves is made for the trip and gone after it.
Item {
    id: root

    default property alias content: fresh.data
    // What the words say now, and which track they are of.
    property var playing: ({})
    property string key
    property bool back: false
    property real contextHeight: 0
    property int originSize: Metrics.iconSm
    readonly property bool turning: slide.running

    property real turn: 1
    property string heldKey
    property var held: ({})
    property var leaving: ({})
    readonly property int side: back ? -1 : 1

    function remember() { held = playing; heldKey = key }

    // The key changes last, and what is held is renewed only after it.
    onPlayingChanged: Qt.callLater(root.remember)
    onKeyChanged: {
        if (visible && Motion.trackTurn > 0 && key !== "" && heldKey !== "" && key !== heldKey) {
            leaving = held
            slide.restart()
        }
        Qt.callLater(root.remember)
    }
    onVisibleChanged: if (!visible) slide.complete()
    Component.onCompleted: remember()

    clip: slide.running

    NumberAnimation {
        id: slide
        target: root
        property: "turn"
        from: 0
        to: 1
        duration: Motion.trackTurn
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Motion.trackCurve
    }

    Loader {
        objectName: "trackLeaving"
        active: slide.running
        width: root.width
        anchors.verticalCenter: parent.verticalCenter
        x: -root.side * root.turn * root.width
        opacity: 1 - root.turn
        sourceComponent: LeavingTrack { track: root.leaving; contextHeight: root.contextHeight; originSize: root.originSize }
    }
    Column {
        id: fresh
        objectName: "trackShown"
        width: root.width
        anchors.verticalCenter: parent.verticalCenter
        x: root.side * (1 - root.turn) * root.width
        opacity: root.turn
        spacing: Metrics.gap2
    }
}
