import QtQuick
import QtQuick.Controls.Basic
import "../Primitives"

// QBZ's ScrollMemory (qbz-qt/qml/controls/ScrollMemory.qml), followed line by line; "QBZ :n" below
// is a line of that file. Every move of the view is kept under the key (QBZ :15-20). restore()
// arms the place the key keeps, as QBZ's step() arms it before the page is built (nav_qt.rs:480-536),
// and the place is re-asserted against rows that load, reset or resize until the settle deadline
// lands it on what is reachable, or until the user takes the view over (QBZ :54-67).
// Chilpa differs in three things. The key is the visit (PageTransition.scrollKeyOf), as QBZ keeps an
// offset per history entry (nav_qt.rs:59-84): a new visit starts at the top and Back restores. A jump
// the page makes itself says so (Visit.moved), and that ends the hold as the user's move does. A new
// key on the same view arms a cycle of its own.
Item {
    id: memory
    property var viewport: null
    property string key: ""
    // QBZ :110-114 and :132-135: how long the place is held, whether it is, and where it is.
    property int settleMs: 2500
    property bool armed: false
    property real wanted: 0
    visible: false

    // Distance from the origin, top margin included, as QBZ's relativeToOrigin keeps it (QBZ :115-118, :137-139).
    function origin() { return viewport ? (viewport.originY || 0) - (viewport.topMargin || 0) : 0 }
    function reach() { return Math.max(0, viewport.contentHeight - viewport.height + (viewport.topMargin || 0) + (viewport.bottomMargin || 0)) }
    // QBZ :131 and :140-145: a hidden view reports nothing, and a place on its way is what is kept.
    // The transition turns the memory off for a page it leaves, so its teardown reports nothing either.
    function remember() {
        if (enabled && key && viewport && viewport.visible)
            Visit.place(key, armed ? wanted : Math.max(0, viewport.contentY - origin()))
    }
    // QBZ :150-168. A place of 0 is a new visit, which starts at the top and restores nothing, as QBZ's
    // forward navigation (nav_qt.rs:433-451). Unlike QBZ :155 a hidden view still arms (Library hides
    // its records while it reads them): apply() waits for it to show.
    function restore() {
        disarm()
        if (!enabled || !key || !viewport) return
        const y = Visit.recall(key, 0)
        if (y <= 0) { viewport.contentY = origin(); return }
        wanted = y
        armed = true
        settle.restart()
        apply()
    }
    // QBZ :170-184: a no-op unless the content can hold the place and something moved the view off it.
    function apply() {
        if (!armed || !viewport || !viewport.visible || reach() < wanted) return
        const y = origin() + wanted
        if (Math.abs(viewport.contentY - y) >= 0.5) viewport.contentY = y
    }
    // QBZ :186-192.
    function disarm() { armed = false; settle.stop() }
    // The page moved its view itself (Visit.moved), or keeps the place its own way: it is the view's now.
    function cancel() { disarm(); remember() }
    // QBZ :194-209: the deadline lands on what is reachable and lets go.
    Timer {
        id: settle
        interval: memory.settleMs
        onTriggered: {
            if (memory.armed && memory.viewport) {
                const land = memory.origin() + Math.min(memory.wanted, memory.reach())
                if (Math.abs(memory.viewport.contentY - land) > 0.5) memory.viewport.contentY = land
            }
            memory.disarm()
        }
    }
    onKeyChanged: restore()
    onEnabledChanged: if (!enabled) disarm()
    // A page that names its view later (a section loaded after the page) arms it then.
    onViewportChanged: if (viewport) Qt.callLater(restore)
    Component.onCompleted: Visit.memories.push(memory)
    Component.onDestruction: Visit.memories = Visit.memories.filter(other => other !== memory)
    // QBZ :211-249.
    Connections {
        target: memory.viewport
        ignoreUnknownSignals: true
        function onContentYChanged() { memory.remember(); memory.apply() }
        function onContentHeightChanged() { memory.apply() }
        function onOriginYChanged() { memory.remember(); memory.apply() }
        function onCountChanged() { memory.apply() }
        function onVisibleChanged() { memory.apply() }
        function onMovingChanged() { if (memory.viewport.moving) memory.disarm() }
    }
    // QBZ :251-258: input that moves the view without raising moving, the wheel and the scrollbar's thumb.
    Connections { target: memory.viewport ? memory.viewport.ScrollBar.vertical : null; function onPressedChanged() { if (target.pressed) memory.disarm() } }
    WheelHandler { parent: memory.viewport; blocking: false; target: null; onWheel: event => { memory.disarm(); event.accepted = false } }
}
