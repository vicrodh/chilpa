import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Theme"

// Placed in a head that rides a list's top margin while the view is folded. A
// drag or the wheel over the head moves the list, as it would over the list
// itself, and a control of the head that takes the keyboard scrolls the list
// until it is in sight: the head rides along. Its handlers act on the head, so
// taps still reach the head's controls and a drag takes over only once it moves.
Item {
    id: rider
    // The cards or rows whose margin the head rides.
    property Flickable list: null
    property bool active: false
    readonly property real first: list ? list.originY - list.topMargin : 0
    readonly property real last: list ? Math.max(first, list.originY + list.contentHeight + list.bottomMargin - list.height) : 0
    function moveTo(y) {
        if (!list) return
        list.cancelFlick()
        list.contentY = Math.max(first, Math.min(last, y))
    }
    // The item that has the keyboard, kept inside the list's view with a gap around it.
    function reveal(item) {
        if (!active || !list || !item) return
        const top = item.mapToItem(list, 0, 0).y
        if (top < 0) moveTo(list.contentY + top - Metrics.gap8)
        else if (top + item.height > list.height) moveTo(list.contentY + top + item.height - list.height + Metrics.gap8)
    }
    // Reveals the item that has the keyboard when it belongs to this head.
    function keep() { for (let at = focused; at; at = at.parent) if (at === rider.parent) { reveal(focused); return } }
    readonly property Item focused: Window.activeFocusItem
    onFocusedChanged: keep()
    DragHandler {
        id: drag
        parent: rider.parent
        enabled: rider.active && rider.list !== null
        target: null
        xAxis.enabled: false
        grabPermissions: PointerHandler.CanTakeOverFromAnything
        property real from: 0
        onActiveChanged: if (active) from = rider.list.contentY
        onTranslationChanged: if (active) rider.moveTo(from - translation.y)
    }
    WheelHandler {
        parent: rider.parent
        enabled: rider.active && rider.list !== null
        target: null
        onWheel: event => rider.moveTo(rider.list.contentY - (event.pixelDelta.y !== 0 ? event.pixelDelta.y : event.angleDelta.y / 120 * DeviceLayout.rowHeight)) // derived: a row per notch of the wheel
    }
}
