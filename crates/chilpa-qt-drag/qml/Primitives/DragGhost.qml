import QtQuick
import QtQuick.Controls.Basic
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What follows the pointer while rows are dragged: the track's title over
// its artist and record, or for a selection its title says how many, with a
// second sheet behind to say it is a pile. Drawn in the layer popups
// are drawn in, so no list clips it; it takes no input. Dragging tracks that
// other parts of the window may take, it is what their drop areas meet: they
// read `tracks`, and one that cannot take them writes why in `refusal`.
Item {
    id: ghost

    // The item `at` is measured in.
    property Item source
    property point at
    property int count: 1
    property string title
    property string detail
    // The gesture that carries the tracks (TrackDrag), when they may leave their list.
    property var drag: null
    readonly property string tracks: drag ? drag.tracks : "[]"
    property string refusal

    // Whether what lies under the pointer took them.
    function land() { return Drag.drop() !== Qt.IgnoreAction }
    onVisibleChanged: if (!visible) refusal = ""
    Drag.active: visible && tracks !== "[]"
    Drag.keys: ["chilpa/tracks"]
    Drag.hotSpot: Qt.point(-Metrics.gap10, -Metrics.gap14)

    readonly property point spot: source ? source.mapToItem(parent, at.x, at.y) : Qt.point(0, 0)

    // The overlay of the source's window: asked of the ghost itself, the
    // answer is lost the moment it has no parent to find a window through.
    parent: source ? source.Overlay.overlay : null
    z: Metrics.tooltipLayer
    x: spot.x + Metrics.gap10
    y: spot.y + Metrics.gap14
    width: lines.width + Metrics.gap22 + (refused.visible ? refused.width + Metrics.gap8 : 0)
    height: lines.height + Metrics.gap12

    Rectangle {
        visible: ghost.count > 1
        x: Metrics.gap4
        y: Metrics.gap4
        width: parent.width
        height: parent.height
        radius: Metrics.radiusMenu
        color: Theme.color.surfaceRaised

        Edge {}
    }
    Rectangle {
        anchors.fill: parent
        radius: Metrics.radiusMenu
        color: Theme.color.surfaceRaised

        Edge { border.color: ghost.refusal === "" ? Theme.color.accent : Theme.color.statusNegative }
    }
    Icon {
        id: refused
        objectName: "dragRefused"
        visible: ghost.refusal !== ""
        x: Metrics.gap10
        anchors.verticalCenter: parent.verticalCenter
        glyph: Icons.ban
        size: Metrics.iconMd
        color: Theme.color.statusNegative
    }
    // The icon's tooltip: with the button held nothing can rest on the icon to ask for it.
    Rectangle {
        objectName: "dragRefusal"
        visible: refused.visible
        y: ghost.height + Metrics.gap6
        // Kept inside the window, whose right edge the pointer may be near.
        x: Math.min(0, (ghost.parent ? ghost.parent.width : 0) - ghost.x - width - Metrics.gap8)
        width: reason.width + Metrics.gap16
        height: reason.height + Metrics.gap12
        radius: Metrics.radiusControl
        color: Theme.color.surfaceRaised
        Edge {}
        Text {
            id: reason
            anchors.centerIn: parent
            width: Math.min(implicitWidth, Metrics.menuMaxWidth)
            wrapMode: Text.Wrap
            text: ghost.refusal
            font.pointSize: Type.meta
            color: Theme.color.textPrimary
        }
    }
    Column {
        id: lines
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap10
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap2

        Text {
            width: Math.min(implicitWidth, Metrics.menuMaxWidth)
            text: ghost.title
            elide: Text.ElideRight
            font.pointSize: Type.meta
            font.weight: Type.medium
            color: Theme.color.textPrimary
        }
        Text {
            width: Math.min(implicitWidth, Metrics.menuMaxWidth)
            visible: ghost.count === 1 && ghost.detail !== ""
            text: ghost.detail
            elide: Text.ElideRight
            font.pointSize: Type.micro
            color: Theme.color.textSecondary
        }
    }
}
