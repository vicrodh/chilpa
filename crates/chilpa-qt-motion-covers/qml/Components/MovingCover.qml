import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.motion.covers
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// What moves over a record's cover. The cover stays under it, drawn by
// whoever owns it: this shows nothing until its first frame is there, and
// opens nothing while covers do not move, it is hidden or the renderer has
// no shaders. It goes over an ArtTile, with its corners.
Item {
    id: cover
    property int album: 0
    property vector4d corners: Qt.vector4d(Metrics.radiusCard, Metrics.radiusCard, Metrics.radiusCard, Metrics.radiusCard)
    // Moves on whenever the listener chooses a cover or takes one away.
    property int chosenRev: 0

    readonly property bool turnedOn: Prefs.rev >= 0 && SettingsModel.kept("appearance.movingCovers") === "true"
    // Set only by the tests, which draw nothing.
    property bool shaded: GraphicsInfo.api !== GraphicsInfo.Software && GraphicsInfo.api !== GraphicsInfo.Null
    readonly property bool onScreen: Window.window !== null && Window.visibility !== Window.Hidden && Window.visibility !== Window.Minimized
    readonly property bool wanted: turnedOn && shaded && onScreen && visible && !Motion.reduced && album > 0 && width > 0
    readonly property bool moving: surface.filled && Window.active
    readonly property int side: Math.round(width * Screen.devicePixelRatio)

    onWantedChanged: again.restart()
    onAlbumChanged: { frames.close(); surface.clear(); again.restart() }
    onSideChanged: again.restart()
    onChosenRevChanged: again.restart()
    Component.onCompleted: again.restart()

    // Several of them change together when a page opens, and the side at
    // every step of a drag: it opens once they rest.
    Timer {
        id: again
        interval: 250
        onTriggered: {
            later.stop()
            if (cover.wanted) { if (!frames.open(cover.album, cover.side)) later.start(); return }
            frames.close()
            surface.clear()
        }
    }

    // Every thread was held by a disk that does not answer.
    Timer { id: later; objectName: "later"; interval: 5000; onTriggered: again.restart() }

    MovingFrames {
        id: frames
        objectName: "movingFrames"
        onArrived: (frame) => surface.show(frame)
    }
    Binding { target: holder; property: "held"; value: !cover.Window.active }
    QtObject { id: holder; property bool held: false; onHeldChanged: frames.hold(held) }

    MovingSurface {
        id: surface
        objectName: "movingSurface"
        anchors.fill: parent
        visible: false
        onDrawn: frames.taken()
    }
    ShaderEffect {
        anchors.fill: parent
        visible: surface.filled
        property variant source: surface
        property size dims: Qt.size(width, height)
        // The frames are square: the shader has nothing to crop.
        property size sourceDims: Qt.size(1, 1)
        property vector4d corners: cover.corners
        vertexShader: "qrc:/qt/qml/app/chilpa/kit/assets/shaders/rounded.vert.qsb"
        fragmentShader: "qrc:/qt/qml/app/chilpa/kit/assets/shaders/rounded.frag.qsb"
    }
}
