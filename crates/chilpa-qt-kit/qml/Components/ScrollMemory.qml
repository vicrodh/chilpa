import QtQuick
import QtQuick.Controls.Basic
import "../Primitives"

// I store distance from the viewport origin, including its top margin. A place waits for content
// that can hold it, the view at the nearest it can meanwhile; once reached it is held a settle window
// more, as QBZ holds it, against rows that load or resize under it. The user, a jump the page makes
// (Visit.moved), a new model, a reset or fewer rows end it.
Item {
    id: memory
    property var viewport: null
    property string key: ""
    // The place while it waits for content that can hold it, or -1: meanwhile it is what is kept.
    property real pending: -1
    // The place once reached, held for the settle window, or -1.
    property real held: -1
    property int settleMs: 2500
    property bool applying: false; property bool hasOrigin: false; property real knownOrigin: 0
    // A place for a new key on the same view waits, the view left alone, for that key's rows: a new
    // model, other rows, or Visit.loaded.
    property bool stale: false; property var restoredOn: null; property string restoredKey: ""
    // Where I last put the view, its end and rows then; and what changed since: content, or the model.
    property real placed: NaN; property real placedEnd: 0; property var rows
    property bool changed: false; property bool swapped: false
    // The user moved the view since the last restore: from then on it stays where the list keeps it when its
    // origin moves. Rows of differing heights (grouped albums) move it; pulling back undid the wheel (issue 63).
    property bool userMoved: false
    visible: false

    function origin() { return viewport ? (viewport.originY || 0) - (viewport.topMargin || 0) : 0 }
    function reach() { return Math.max(0, viewport.contentHeight - viewport.height + (viewport.topMargin || 0) + (viewport.bottomMargin || 0)) }
    // As QBZ's _live: a hidden list, or one without rows, is not the page seen (reading its model can crash).
    function remember() {
        if (enabled && key && viewport && viewport.visible && viewport.count !== 0 && !applying)
            Visit.place(key, pending >= 0 ? pending : held >= 0 ? held : Math.max(0, viewport.contentY - origin()))
    }
    function restore() {
        userMoved = changed = swapped = false; pending = held = -1; settle.stop()
        if (!enabled || !key) return
        pending = Visit.recall(key, 0)
        stale = pending > 0 && !!viewport && viewport === restoredOn && key !== restoredKey
        restoredOn = viewport; restoredKey = key; rows = viewport?.count
        resume()
    }
    function release() { pending = held = -1; stale = false; settle.stop(); remember() }
    function cancel() { release() }
    function takeOver() { userMoved = true; release() }
    // The page's content for its key has come.
    function loaded() { if (stale) { stale = false; resume() } }
    function hold() { changed = true; Qt.callLater(check) }
    function rebase() {
        // Virtualized fractional strides can change origin by floating-point noise
        // before contentY observers remember the user's new position.
        if (pending < 0 && hasOrigin && Math.abs(origin() - knownOrigin) < 0.001) return
        if (userMoved && pending < 0) { knownOrigin = origin(); hasOrigin = true; return remember() }
        resume(true)
    }
    // Waiting, every change shows the place again; held, only rows that load or resize keep it.
    function check() {
        if (!enabled || !viewport || pending < 0 && held < 0) return
        const moved = Math.abs(viewport.contentY - placed) > 0.5, end = reach()
        const clamped = changed && Math.abs(viewport.contentY - origin() - end) < 0.5 && end < placedEnd - 0.5
        if (held >= 0 && (swapped || viewport.count < rows || moved && !clamped)) return release()
        if (stale && (swapped || viewport.count !== rows)) stale = false
        changed = swapped = false
        resume()
    }
    function resume(rebase) {
        if (!enabled || !viewport || stale || (!rebase && pending < 0 && held < 0)) return
        const offset = pending >= 0 ? pending : held >= 0 ? held : Visit.recall(key, 0)
        if (!rebase && typeof viewport.forceLayout === "function") viewport.forceLayout()
        const start = origin(), end = reach()
        knownOrigin = start; hasOrigin = true
        applying = true; viewport.contentY = start + Math.min(offset, end); applying = false
        placed = viewport.contentY; placedEnd = end; rows = viewport.count
        if (pending < 0 || end < pending) return
        if (pending > 0) { held = pending; settle.restart() }
        pending = -1
    }
    // Then it lands on what it reaches and lets go, as QBZ's deadline does.
    Timer { id: settle; interval: memory.settleMs; onTriggered: memory.release() }
    onKeyChanged: restore()
    onEnabledChanged: if (!enabled) { pending = held = -1; settle.stop() }
    onViewportChanged: { hasOrigin=false; if (viewport) Qt.callLater(restore) }
    Component.onCompleted: Visit.memories.push(memory)
    Component.onDestruction: Visit.memories = Visit.memories.filter(other => other !== memory)
    Connections {
        target: memory.viewport
        ignoreUnknownSignals: true
        function onContentHeightChanged() { memory.hold() }
        function onCountChanged() { memory.hold() }
        function onHeightChanged() { memory.hold() }
        function onVisibleChanged() { memory.hold() }
        function onModelChanged() { memory.swapped = true; memory.hold() }
        function onOriginYChanged() { if (memory.applying) return; if (memory.pending >= 0 || memory.held >= 0) memory.hold(); else memory.rebase() }
        function onContentYChanged() { if (!memory.applying && memory.key && memory.viewport) memory.pending >= 0 || memory.held >= 0 ? Qt.callLater(memory.check) : memory.remember() }
        function onMovementStarted() { memory.takeOver() }
    }
    Connections { target: memory.viewport ? memory.viewport.ScrollBar.vertical : null; function onPressedChanged() { if (target.pressed) memory.takeOver() } }
    WheelHandler { parent: memory.viewport; blocking: false; target: null; onWheel: event => { memory.takeOver(); event.accepted = false } }
}
