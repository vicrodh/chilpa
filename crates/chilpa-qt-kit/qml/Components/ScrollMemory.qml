import QtQuick
import QtQuick.Controls.Basic
import "../Primitives"

// I store distance from the viewport origin, including its top margin.
// A place below the top is held for a settle window, as QBZ holds it: a
// model reset sends a view to the top, rows arrive late, a view is shown
// again, and each puts the place back until the window ends or the user
// scrolls. At the end, a page that never grew back lands on what it reaches.
Item {
    id: memory
    property var viewport: null
    property string key: ""
    // The place held, or -1. Nothing is saved while it is held: what is kept
    // is the place meant, not where a reset left the view.
    property real pending: -1
    property int settleMs: 2500
    property bool applying: false
    property bool hasOrigin: false
    property real knownOrigin: 0
    // The user moved the view since the last restore. From then on the view
    // stays where the list keeps it when its origin moves: a list whose rows
    // differ in height (grouped albums) moves its origin as it scrolls, and
    // pulling the view back to the saved offset undid every turn of the
    // wheel (issue 63).
    property bool userMoved: false
    visible: false

    function origin() { return viewport ? (viewport.originY || 0) - (viewport.topMargin || 0) : 0 }
    function remember() {
        if (enabled && key && viewport && !applying && pending < 0)
            Visit.keep(key, Math.max(0, viewport.contentY - origin()))
    }
    function restore() {
        userMoved = false
        pending = enabled && key ? Visit.recall(key, 0) : -1
        resume()
        // The top needs no holding: a new visit starts there.
        if (pending > 0) settle.restart()
        else { pending = -1; settle.stop() }
    }
    function cancel() { pending = -1; settle.stop(); remember() }
    // A wheel, a drag or the scrollbar: from then on the place is the user's.
    function takeOver() { userMoved = true; pending = -1; settle.stop() }
    function rebase() {
        // Virtualized fractional strides can change origin by floating-point noise
        // before contentY observers remember the user's new position.
        if (pending < 0 && hasOrigin && Math.abs(origin() - knownOrigin) < 0.001) return
        if (userMoved && pending < 0) {
            knownOrigin = origin()
            hasOrigin = true
            remember()
            return
        }
        resume(true)
    }
    function resume(rebase, land) {
        if (!enabled || !viewport || (!rebase && pending < 0)) return
        const offset = pending >= 0 ? pending : Visit.recall(key, 0)
        if (!rebase && typeof viewport.forceLayout === "function") viewport.forceLayout()
        const start = origin()
        knownOrigin = start
        hasOrigin = true
        const end = Math.max(0, viewport.contentHeight - viewport.height
            + (viewport.topMargin || 0) + (viewport.bottomMargin || 0))
        // A place held waits for content that can hold it; the deadline lands on what is there.
        if (pending > 0 && end < offset && !land) return
        applying = true
        viewport.contentY = start + Math.min(offset, end)
        applying = false
    }
    Timer {
        id: settle
        interval: memory.settleMs
        onTriggered: {
            if (memory.pending < 0) return
            memory.resume(false, true)
            memory.pending = -1
            memory.remember()
        }
    }
    onKeyChanged: restore()
    onViewportChanged: { hasOrigin=false; if (viewport) Qt.callLater(restore) }
    Connections {
        target: memory.viewport
        ignoreUnknownSignals: true
        function onContentHeightChanged() { Qt.callLater(memory.resume) }
        function onCountChanged() { Qt.callLater(memory.resume) }
        function onVisibleChanged() { Qt.callLater(memory.resume) }
        function onOriginYChanged() { if (!memory.applying) memory.rebase() }
        function onContentYChanged() {
            if (memory.applying || !memory.key || !memory.viewport) return
            if (memory.pending >= 0) Qt.callLater(memory.resume)
            else memory.remember()
        }
        function onMovementStarted() {
            memory.takeOver()
            memory.remember()
        }
    }
    Connections {
        target: memory.viewport ? memory.viewport.ScrollBar.vertical : null
        function onPressedChanged() { if (target.pressed) memory.takeOver() }
    }
    WheelHandler {
        parent: memory.viewport
        blocking: false
        target: null
        onWheel: event => { memory.takeOver(); event.accepted = false }
    }
}
