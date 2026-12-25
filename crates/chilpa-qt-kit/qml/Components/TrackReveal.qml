import QtQuick

Item {
    id: reveal
    required property var host
    required property var view
    property string wanted
    signal taken()

    function stop() { settle.stop() }
    function request() {
        const model = host.model
        if (!host.visible || !model || !wanted || typeof model.rowOfPath !== "function") return
        if (["listenlist", "queue", "history"].indexOf(model.kind) >= 0) return
        const row = model.rowOfPath(wanted)
        if (row < 0) return
        settle.path = wanted
        settle.row = -1
        settle.ticks = 0
        settle.still = 0
        taken()
        choose(row)
        center(row)
        settle.restart()
    }
    function choose(row) {
        settle.row = row
        host.model.select(row, 0)
        host.cursorRow = row
    }
    function center(row) {
        host.positionAt(row, ListView.Center)
        const viewport = host.viewport
        const item = host.fitContent && viewport ? view.itemAtIndex(row) : null
        if (!item) return
        const top = item.mapToItem(viewport.contentItem, 0, 0).y - (viewport.height - item.height) / 2
        const last = viewport.originY + Math.max(0, viewport.contentHeight - viewport.height)
        viewport.contentY = Math.max(viewport.originY, Math.min(last, top))
    }

    onWantedChanged: Qt.callLater(reveal.request)
    Component.onCompleted: Qt.callLater(reveal.request)

    Timer {
        id: settle
        property string path
        property int row
        property int ticks
        property int still
        interval: 100
        repeat: true
        onTriggered: {
            const scroller = reveal.host.fitContent && reveal.host.viewport ? reveal.host.viewport : reveal.view
            if (!reveal.host.visible || scroller.dragging || reveal.view.scrollbarHeld) { stop(); return }
            const found = reveal.host.model.rowOfPath(path)
            if (found < 0) { if (++ticks >= 10) stop(); return }
            if (found !== row) {
                still = 0
                reveal.choose(found)
            }
            const before = scroller.contentY
            reveal.center(row)
            still = Math.abs(scroller.contentY - before) < 1 ? still + 1 : 0
            if (still >= 4 || ++ticks >= 10) stop()
        }
    }
    WheelHandler {
        parent: reveal.host.fitContent && reveal.host.viewport ? reveal.host.viewport : reveal.host
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        blocking: false
        onWheel: settle.stop()
    }
    Connections {
        target: reveal.host
        ignoreUnknownSignals: true
        function onVisibleChanged() { Qt.callLater(reveal.request) }
        function onUserScrollStarted() { settle.stop() }
    }
    Connections {
        target: reveal.host.model
        ignoreUnknownSignals: true
        function onCountChanged() { Qt.callLater(reveal.request) }
        function onModelReset() { Qt.callLater(reveal.request) }
    }
}
