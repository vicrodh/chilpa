import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// A cover and what moves over it: the first record of the library here, which
// moves when it has an animated cover and the setting is on.
Item {
    implicitWidth: Metrics.heroArt
    implicitHeight: Metrics.heroArt
    ArtTile { id: still; anchors.fill: parent }
    MovingCover { anchors.fill: still; corners: still.corners; album: 1 }
}
