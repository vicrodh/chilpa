import QtQuick
import QtQuick.Controls.Basic
import "../Primitives"

// I store distance from the viewport origin, including its top margin.
Item {
    id: memory
    property var viewport: null
    property string key: ""
    property real pending: -1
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
        pending = key ? Visit.recall(key, 0) : -1
        resume()
    }
    function cancel() { pending = -1; remember() }
    // A place opened anew drops what was kept for it, and starts at its top.
    function forget() {
        pending = -1
        userMoved = false
        if (key) Visit.keep(key, 0)
    }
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
    function resume(rebase) {
        if (!enabled || !viewport || (!rebase && pending < 0)) return
        const offset = pending >= 0 ? pending : Visit.recall(key, 0)
        if (!rebase && typeof viewport.forceLayout === "function") viewport.forceLayout()
        const start = origin()
        knownOrigin = start
        hasOrigin = true
        const end = Math.max(0, viewport.contentHeight - viewport.height
            + (viewport.topMargin || 0) + (viewport.bottomMargin || 0))
        applying = true
        viewport.contentY = start + Math.min(offset, end)
        applying = false
        if (end >= pending) pending = -1
    }
    onKeyChanged: restore()
    onViewportChanged: { hasOrigin=false; if (viewport) Qt.callLater(restore) }
    Connections {
        target: memory.viewport
        ignoreUnknownSignals: true
        function onContentHeightChanged() { Qt.callLater(memory.resume) }
        function onOriginYChanged() { if (!memory.applying) memory.rebase() }
        function onContentYChanged() {
            if (memory.applying || !memory.key || !memory.viewport) return
            if (memory.pending >= 0) Qt.callLater(memory.resume)
            else memory.remember()
        }
        function onMovementStarted() {
            memory.userMoved = true
            memory.pending = -1
            memory.remember()
        }
    }
    Connections {
        target: memory.viewport ? memory.viewport.ScrollBar.vertical : null
        function onPressedChanged() {
            if (target.pressed) { memory.userMoved = true; memory.pending = -1 }
        }
    }
    WheelHandler {
        parent: memory.viewport
        blocking: false
        target: null
        onWheel: event => { memory.userMoved = true; memory.pending = -1; event.accepted = false }
    }
}
