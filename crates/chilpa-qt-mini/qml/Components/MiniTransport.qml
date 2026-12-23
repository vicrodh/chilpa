import QtQuick
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Primitives"
import "../Theme"

// The buttons of the mini player (02-mini §1.5): shuffle, previous, play or
// pause, next, repeat and the heart, in a line whose sizes the footer sets,
// since it mounts this three times at three scales. Their centers are `step`
// apart, each at a whole pixel. Repeat takes shuffle's glyph size, as in
// QBZ. Play has no loading state.
Item {
    id: transport

    property int side: Metrics.button30
    property int iconShuffle: Metrics.iconMd
    property int iconSkip: Metrics.iconNav
    property int iconPlay: Metrics.iconSkip
    property bool lightForeground: false
    // Everything needs a track; play also takes an idle queue with tracks.
    property bool able: true
    property bool playAble: able
    // From one button's center to the next, and where the first one's is.
    property real step: side + Metrics.gap10
    property real first: side / 2 // derived: the first button at the start
    function place(at) { return Math.round(first + at * step - side / 2) } // derived: centered on its step
    implicitWidth: side + step * 5 // derived: six buttons
    implicitHeight: side

    TransportButton {
        x: transport.place(0)
        objectName: "miniShuffle"
        glyph: Icons.arrowsShuffle
        iconSize: transport.iconShuffle
        side: transport.side
        active: Player.shuffle
        able: transport.able
        lightForeground: transport.lightForeground
        onClicked: Player.toggleShuffle()
    }
    TransportButton {
        x: transport.place(1)
        glyph: Icons.playerSkipBackFilled
        filled: true
        iconSize: transport.iconSkip
        side: transport.side
        able: transport.able
        lightForeground: transport.lightForeground
        onClicked: Player.previous()
    }
    TransportButton {
        x: transport.place(2)
        objectName: "miniPlay"
        glyph: Player.playing && !Player.paused ? Icons.playerPauseFilled : Icons.playerPlayFilled
        filled: true
        iconSize: transport.iconPlay
        side: transport.side
        able: transport.playAble
        lightForeground: transport.lightForeground
        onClicked: Player.toggle()
    }
    TransportButton {
        x: transport.place(3)
        glyph: Icons.playerSkipForwardFilled
        filled: true
        iconSize: transport.iconSkip
        side: transport.side
        able: transport.able
        lightForeground: transport.lightForeground
        onClicked: Player.next()
    }
    TransportButton {
        x: transport.place(4)
        glyph: Player.repeat === 2 ? Icons.repeatOnce : Icons.repeat
        iconSize: transport.iconShuffle
        side: transport.side
        active: Player.repeat !== 0
        able: transport.able
        lightForeground: transport.lightForeground
        onClicked: Player.cycleRepeat()
    }
    MiniHeart {
        x: transport.place(5)
        iconSize: transport.iconShuffle
        side: transport.side
        lightForeground: transport.lightForeground
    }
}
