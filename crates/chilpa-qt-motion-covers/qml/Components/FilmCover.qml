import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.motion.covers
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The video of a record over its cover, in the immersive view. The cover
// stays under it, drawn by whoever owns it: this shows nothing until its
// first picture is there. A program of its own decodes the video and ends
// when this closes, which is what gives its memory back.
Item {
    id: cover
    property int album: 0
    property vector4d corners: Qt.vector4d(Metrics.radiusCard, Metrics.radiusCard, Metrics.radiusCard, Metrics.radiusCard)
    // Moves on whenever the listener chooses a cover or takes one away.
    property int chosenRev: 0

    readonly property bool turnedOn: Prefs.rev >= 0 && SettingsModel.kept("appearance.movingCoversImmersive") === "true"
    readonly property bool onScreen: Window.window !== null && Window.visibility !== Window.Hidden && Window.visibility !== Window.Minimized
    // The surface learns the card only where a picture can be taken from it.
    readonly property bool wanted: turnedOn && onScreen && visible && !Motion.reduced && album > 0 && surface.card !== ""
    readonly property bool moving: surface.filled && Window.active

    onWantedChanged: again.restart()
    onAlbumChanged: { stop(); again.restart() }
    onChosenRevChanged: again.restart()
    Component.onCompleted: again.restart()

    function stop() { frames.close(); surface.clear() }

    // Several of them change together when the view opens, and the record at
    // every step through a queue: it opens once they rest.
    Timer {
        id: again
        interval: 250
        onTriggered: {
            later.stop()
            if (cover.wanted) { if (!frames.open(cover.album, surface.card)) later.start(); return }
            cover.stop()
        }
    }

    // Every thread was held by a disk that does not answer.
    Timer { id: later; objectName: "later"; interval: 5000; onTriggered: again.restart() }

    FilmFrames {
        id: frames
        objectName: "filmFrames"
        onArrived: (memory, shape, modern, full) => {
            picture.modern = modern ? 1 : 0
            picture.full = full ? 1 : 0
            picture.sourceDims = Qt.size(shape[0], shape[1])
            surface.show(memory, shape)
        }
        onEnded: surface.clear()
    }
    Binding { target: holder; property: "held"; value: !cover.Window.active }
    QtObject { id: holder; property bool held: false; onHeldChanged: frames.hold(held) }

    FilmSurface {
        id: surface
        objectName: "filmSurface"
        anchors.fill: parent
        onDrawn: frames.taken()
        onRefused: cover.stop()
    }
    FilmTint { id: tinted; of: surface; anchors.fill: parent }
    ShaderEffect {
        id: picture
        anchors.fill: parent
        visible: surface.filled
        property variant light: surface
        property variant tint: tinted
        property size dims: Qt.size(width, height)
        property size sourceDims: Qt.size(1, 1)
        property vector4d corners: cover.corners
        property real modern: 1
        property real full: 0
        vertexShader: "qrc:/qt/qml/app/chilpa/motion/covers/assets/shaders/film.vert.qsb"
        fragmentShader: "qrc:/qt/qml/app/chilpa/motion/covers/assets/shaders/film.frag.qsb"
    }
}
