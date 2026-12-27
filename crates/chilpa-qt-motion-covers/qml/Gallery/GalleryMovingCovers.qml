import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// A cover and what moves over it: the first record of the library here, which
// moves when it has an animated cover and the setting is on. Beside it, the
// same with its video, which the immersive view has a setting for.
Row {
    spacing: Metrics.gap8
    ArtTile {
        id: still
        width: Metrics.heroArt
        height: width
        MovingCover { anchors.fill: parent; corners: still.corners; album: 1 }
    }
    ArtTile {
        id: under
        width: Metrics.heroArt
        height: width
        FilmCover { anchors.fill: parent; corners: under.corners; album: 1 }
    }
}
