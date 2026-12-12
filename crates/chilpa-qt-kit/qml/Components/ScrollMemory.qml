import QtQuick
import QtQuick.Controls.Basic
import "../Primitives"

// I store distance from the viewport origin, including its top margin.
// A place is held until the content can hold it, however long its rows take,
// and the view shows the nearest it can meanwhile. Once reached it is held a
// settle window more, as QBZ holds it, against the content moving under it:
// rows loading, resizing or reset, the origin or the height moving. A move the
// page makes while the content stands still, a new model once the place is
// reached, a wheel, a drag or the scrollbar end the hold.
Item {
    id: memory
    property var viewport: null
    property string key: ""
    // The place held, or -1. While it is held it is what is kept, never where
    // a reset or a short page left the view.
    property real pending: -1
    property int settleMs: 2500
    property bool applying: false
    property bool hasOrigin: false
    property real knownOrigin: 0
    // Where I last put the view, its end and rows then, and whether the page gave it another model since.
    property real placed: NaN
    property real placedEnd: 0
    property var rows
    property bool swapped: false
    // The user moved the view since the last restore: from then on it stays where the list
    // keeps it when its origin moves. A list whose rows differ in height (grouped albums)
    // moves its origin as it scrolls; pulling the view back undid every turn of the wheel (issue 63).
    property bool userMoved: false
    visible: false

    function origin() { return viewport ? (viewport.originY || 0) - (viewport.topMargin || 0) : 0 }
    function reach() { return Math.max(0, viewport.contentHeight - viewport.height + (viewport.topMargin || 0) + (viewport.bottomMargin || 0)) }
    // As QBZ's _live: a hidden list, or one without rows (its model taken away), is not the page
    // the user sees. The count says so; reading a list's model while it swaps one crashes Qt.
    function remember() {
        if (enabled && key && viewport && viewport.visible && viewport.count !== 0 && !applying)
            Visit.place(key, pending >= 0 ? pending : Math.max(0, viewport.contentY - origin()))
    }
    function restore() {
        userMoved = false; swapped = false; settle.stop()
        pending = enabled && key ? Visit.recall(key, 0) : -1
        resume()
    }
    function release() { pending = -1; settle.stop(); remember() }
    function cancel() { release() }
    // A wheel, a drag or the scrollbar: from then on the place is the user's.
    function takeOver() { userMoved = true; release() }
    function rebase() {
        // Virtualized fractional strides can change origin by floating-point noise
        // before contentY observers remember the user's new position.
        if (pending < 0 && hasOrigin && Math.abs(origin() - knownOrigin) < 0.001) return
        if (userMoved && pending < 0) { knownOrigin = origin(); hasOrigin = true; return remember() }
        resume(true)
    }
    // At the end of a turn, once the view and its content have both moved: a
    // view sent to its start by new rows or a new model, or to its end by a
    // shorter page, is the content's doing; any other move is the page's.
    function check() {
        if (pending < 0 || !enabled || !viewport) return
        const offset = viewport.contentY - origin(), end = reach()
        const layout = offset < 0.5 && (swapped || viewport.count !== rows) || offset > end - 0.5 && end < placedEnd - 0.5
        if (swapped && settle.running || Math.abs(viewport.contentY - placed) > 0.5 && !layout) return release()
        swapped = false
        resume()
    }
    function resume(rebase) {
        if (!enabled || !viewport || (!rebase && pending < 0)) return
        const offset = pending >= 0 ? pending : Visit.recall(key, 0)
        if (!rebase && typeof viewport.forceLayout === "function") viewport.forceLayout()
        const start = origin(), end = reach()
        knownOrigin = start; hasOrigin = true
        applying = true; viewport.contentY = start + Math.min(offset, end); applying = false
        placed = viewport.contentY; placedEnd = end; rows = viewport.count
        if (pending < 0 || end < pending || settle.running) return
        if (pending > 0) settle.restart()
        else pending = -1
    }
    // A place the content can no longer hold goes back to waiting for it.
    Timer { id: settle; interval: memory.settleMs; onTriggered: if (memory.viewport && memory.reach() >= memory.pending) memory.release() }
    onKeyChanged: restore()
    onViewportChanged: { hasOrigin=false; if (viewport) Qt.callLater(restore) }
    Connections {
        target: memory.viewport
        ignoreUnknownSignals: true
        function onContentHeightChanged() { Qt.callLater(memory.check) }
        function onCountChanged() { Qt.callLater(memory.check) }
        function onHeightChanged() { Qt.callLater(memory.check) }
        function onVisibleChanged() { Qt.callLater(memory.check) }
        function onModelChanged() { memory.swapped = true; Qt.callLater(memory.check) }
        function onOriginYChanged() { if (memory.applying) return; if (memory.pending >= 0) Qt.callLater(memory.check); else memory.rebase() }
        function onContentYChanged() { if (!memory.applying && memory.key && memory.viewport) memory.pending >= 0 ? Qt.callLater(memory.check) : memory.remember() }
        function onMovementStarted() { memory.takeOver() }
    }
    Connections {
        target: memory.viewport ? memory.viewport.ScrollBar.vertical : null
        function onPressedChanged() { if (target.pressed) memory.takeOver() }
    }
    WheelHandler { parent: memory.viewport; blocking: false; target: null; onWheel: event => { memory.takeOver(); event.accepted = false } }
}
