import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"

// Tracks heard lately, each the way in to what sounds like it.
Column {
    id: shelf
    property var seeds: []
    signal opened(double track)
    signal played(double track)
    spacing: Metrics.gap12

    Column {
        width: parent.width
        SectionHeader { width: parent.width; title: I18n.tr("More like what you played", I18n.rev) }
        Text {
            width: parent.width
            text: I18n.tr("50 tracks each, from your own files", I18n.rev)
            wrapMode: Text.WordWrap
            font.pointSize: Type.meta
            color: Theme.color.textSecondary
        }
    }
    Grid {
        x: Metrics.cardRing
        columns: CardLayout.columns(shelf.width)
        spacing: Metrics.gridGap
        Repeater {
            model: shelf.seeds
            CollageCard {
                required property var modelData
                objectName: "like-" + modelData.id
                width: CardLayout.cardWidth
                name: I18n.trArgs("Like {}", [modelData.title], I18n.rev)
                detail: modelData.artist ? I18n.trArgs("From {}", [modelData.artist], I18n.rev) : ""
                covers: modelData.cover ? [modelData.cover] : []
                glyph: Icons.waveSine
                onOpened: shelf.opened(modelData.id)
                onPlayed: shelf.played(modelData.id)
            }
        }
    }
}
