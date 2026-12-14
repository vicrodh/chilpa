import QtQuick
import QtQuick.Window
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The player's Play. While a track asked for is on its way a ring stands in
// for the glyph, so the button never offers Play for audio that has not come,
// and a click still pauses and plays (QBZ's TransportControls.qml, its
// loading ring). The ring breathes on the shared clock, held only while it
// shows.
IconButton {
    id: button

    readonly property bool loading: Player.loading
    readonly property bool windowPresented: !!Window.window && Window.window.visible && Window.window.visibility !== Window.Minimized
    readonly property bool moving: loading && visible && windowPresented && !Motion.reduced
    property bool holding: false
    property real phase: 0

    tip: Player.playing && !Player.paused ? I18n.tr("Pause", I18n.rev) : I18n.tr("Play", I18n.rev)
    glyph: loading ? "" : Player.playing && !Player.paused ? Icons.playerPauseFilled : Icons.playerPlayFilled
    filled: true
    size: Metrics.button32
    iconSize: Metrics.iconSkip
    tone: "primary"
    onClicked: Player.toggle()

    function sync() {
        if (moving === holding) return
        holding = moving
        if (holding) Pulse.hold()
        else Pulse.release()
    }
    onMovingChanged: sync()
    Component.onCompleted: sync()
    Component.onDestruction: if (holding) Pulse.release()
    Connections {
        target: button.moving ? Pulse : null
        function onMsChanged() { button.phase = (button.phase + 2 * Math.PI * Pulse.period / Motion.loadingBreath) % (2 * Math.PI) }
    }

    Rectangle {
        objectName: "loadingRing"
        anchors.centerIn: parent
        visible: button.loading
        width: button.size - Metrics.loadingRingInset
        height: width
        radius: width / 2 // derived: a circle
        color: "transparent"
        border.width: Metrics.loadingRingStroke
        border.color: Theme.color.accent
        // A Rectangle cannot draw three quarters of a ring: QBZ's turns by
        // breathing instead.
        opacity: 0.35 + 0.45 * (1 + Math.sin(button.phase)) / 2
    }
}
