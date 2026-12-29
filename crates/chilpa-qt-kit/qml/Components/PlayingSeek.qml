import QtQuick
import QtQuick.Controls.Basic
import "../Primitives"

// "Go to source" opens the list that plays; this brings its playing track into
// view, once, on whichever list of that visit has it. It moves nothing when the
// track is in sight or not listed, and stops for good as the user scrolls.
Item {
    id: seek
    // The list that opens rows, its model and the view that draws them.
    required property var host
    required property var model
    required property var view
    property double visit: 0
    // Room at the foot that something floats over.
    property real inset: 0
    // How long rows still loading or changing height are followed.
    property int settleMs: 1500
    property bool holding: false
    property bool own: false
    visible: false

    readonly property bool asked: Visit.sought === visit
    readonly property bool shown: !!view && view.visible
    readonly property bool following: shown && (asked || holding)
    readonly property int count: model ? model.count : 0
    readonly property bool ready: !!model && model.ready === true
    // What scrolls: the view itself, or the page that holds a list as tall as its rows.
    readonly property var scroller: {
        if (!following) return null
        if (view.interactive) return view
        for (let up = view.parent; up; up = up.parent) if (up.contentY !== undefined && up.interactive !== undefined) return up
        return null
    }
    onFollowingChanged: later()
    onScrollerChanged: later()
    onCountChanged: { if (!holding && settle.running) settle.restart(); later() }
    onReadyChanged: later()
    function later() { if (following) looking.restart() }
    function stop() {
        if (asked) Visit.sought = -1
        holding = false; settle.stop(); looking.stop()
    }

    function look() {
        if (!following || !scroller) return
        const row = count > 0 ? model.playingRow() : -1
        if (row < 0) {
            // Another list of this page may have it, or the rest of this one be on its way.
            if (ready && !settle.running) settle.restart()
            return
        }
        if (!holding) { Visit.sought = -1; holding = true; settle.restart() }
        view.forceLayout()
        const item = view.itemAtIndex(row)
        if (item && inSight(item)) return
        own = true
        if (scroller === view) {
            // Bands of a grouped list throw off the estimate of a far row.
            if (view.section.property !== "" && !item) host.jumpTo(row)
            else { Visit.moved(view); view.positionViewAtIndex(row, ListView.Center) }
        } else {
            const top = item ? item.y : view.contentHeight * row / Math.max(1, view.count), tall = item ? item.height : 0 // derived: an even share, until the row is made
            const at = view.contentItem.mapToItem(scroller.contentItem, 0, top).y - (scroller.height - inset - tall) / 2 // derived: the middle of what is in sight
            Visit.moved(scroller)
            scroller.contentY = Math.max(scroller.originY, Math.min(at, scroller.originY + scroller.contentHeight + scroller.bottomMargin - scroller.height))
        }
        own = false
    }
    function inSight(item) {
        const top = item.mapToItem(scroller, 0, 0).y
        return top >= 0 && top + item.height <= scroller.height - inset
    }

    Timer { id: looking; interval: 0; onTriggered: seek.look() }
    Timer { id: settle; interval: seek.settleMs; onTriggered: seek.stop() }
    Connections { target: seek.model; ignoreUnknownSignals: true; function onModelReset() { seek.later() } }
    Connections { target: seek.following ? seek.view : null; function onContentHeightChanged() { seek.later() } }
    Connections {
        target: seek.scroller
        ignoreUnknownSignals: true
        function onContentHeightChanged() { seek.later() }
        function onContentYChanged() { if (!seek.own) seek.later() }
        function onMovingChanged() { if (seek.scroller && seek.scroller.moving) seek.stop() }
    }
    // A page that moves its own view, to a letter or to the top, has the last word.
    Connections { target: Visit; enabled: seek.following; function onMovesChanged() { if (!seek.own) seek.stop() } }
    Connections { target: seek.scroller ? seek.scroller.ScrollBar.vertical : null; function onPressedChanged() { if (target.pressed) seek.stop() } }
    // Never without a parent: the engine would collect it.
    WheelHandler { parent: seek.scroller || seek; enabled: seek.following; blocking: false; target: null; onWheel: event => { seek.stop(); event.accepted = false } }
}
