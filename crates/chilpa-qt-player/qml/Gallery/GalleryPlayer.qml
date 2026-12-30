import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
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
        // Halfway from one track to the next, held still.
        TurningCover { width: Metrics.lcdArt; height: Metrics.lcdArt; turn: 0.5 }
        TurningTrack {
            width: gallery.width - Metrics.contentX * 2 // derived: the margins on both sides
            height: Metrics.lcdHeight
            LeavingTrack { width: parent.width; contextHeight: Metrics.button26; track: ({ title: "Adagio", artist: "Orquesta", album: "Aranjuez", glyph: Icons.waveSquare }) }
        }
    }
}
