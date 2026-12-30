import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The player's cover. A new one pushes the old one out of the frame, each
// with its own rounded corners. Both are plain tiles whose width changes, so
// there is no clip, no layer and no shader of its own; at rest the second is
// not drawn, and it holds the decode the first already has.
Item {
    id: root

    property url source
    property int radius: Metrics.radiusArtSmall
    // The next track comes from the right, the previous one from the left.
    property bool back: false
    readonly property bool turning: waiting.running || slide.running

    // The cover on its way out, and how far the new one has come in.
    property url settled
    property url last
    property real turn: 1
    readonly property real travel: width + Metrics.gap6

    function rest() {
        slide.stop()
        waiting.stop()
        turn = 1
        settled = source
    }
    // The old cover stays until the new one can be drawn, for a moment at most.
    function check() {
        if (waiting.running && (String(source) === "" || fresh.ready)) begin()
    }
    function begin() {
        waiting.stop()
        slide.restart()
    }

    onSourceChanged: {
        const before = last
        last = source
        if (!visible || Motion.trackTurn === 0 || String(settled) === "" || String(source) === String(settled) || !held.ready) {
            rest()
            return
        }
        if (slide.running) {
            // The picture of a track that came without one yet: it is drawn
            // on the tile already sliding.
            if (String(before) === "") return
            slide.stop()
            settled = before
        }
        turn = 0
        waiting.restart()
        // The binding of the tile below may run after this.
        Qt.callLater(root.check)
    }
    Component.onCompleted: { last = source; settled = source }

    Timer { id: waiting; interval: Motion.coverWait; onTriggered: root.begin() }
    NumberAnimation {
        id: slide
        target: root
        property: "turn"
        from: 0
        to: 1
        duration: Motion.trackTurn
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Motion.trackCurve
        onFinished: root.rest()
    }

    ArtTile {
        id: held
        objectName: "coverLeaving"
        visible: root.turn < 1 && width > radius
        height: root.height
        width: Math.max(0, (1 - root.turn) * root.travel - Metrics.gap6) // derived: what the new one has not taken yet
        x: root.back ? root.width - width : 0
        radius: root.radius
        source: root.settled
    }
    ArtTile {
        id: fresh
        objectName: "coverShown"
        // Narrower than its own corner it is only a line.
        visible: width > radius
        height: root.height
        width: Math.max(0, root.turn * root.travel - Metrics.gap6) // derived: the whole frame at rest
        x: root.back ? 0 : root.width - width
        radius: root.radius
        source: root.source
        onReadyChanged: root.check()
    }
}
