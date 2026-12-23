import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Components"
import "../Patterns"

// What plays, how it goes out, and its heart.
Rectangle {
    id: gallery
    color: Theme.color.surfacePlayer
    implicitWidth: Metrics.settingsMaxWidth
    implicitHeight: pieces.implicitHeight + Metrics.contentX * 2 // derived: the sample and its margins
    Column {
        id: pieces
        x: Metrics.contentX
        y: Metrics.contentX
        spacing: Metrics.contentX
        PlayingHeart {}
        LoopButton {}
        PlayerLcd { width: gallery.width - Metrics.contentX * 2 } // derived: the margins on both sides
        QualityTooltip {}
    }
}
