import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "../Components"

// The five moods, always in the same order. One that fills takes the place it
// already had, and the others stay as they are.
Column {
    id: shelf
    property var moods: []
    // Said under one with too little music.
    property string waiting
    signal opened(string key)
    signal played(string key)
    spacing: Metrics.gap12

    SectionHeader { width: parent.width; title: I18n.tr("Pick a mood", I18n.rev) }
    Grid {
        objectName: "moodGrid"
        x: Metrics.cardRing
        columns: CardLayout.columns(shelf.width)
        spacing: Metrics.gridGap
        Repeater {
            model: shelf.moods.length
            Loader {
                id: place
                required property int index
                readonly property var card: shelf.moods[index] || ({})
                readonly property string name: I18n.tr(card.name || "", I18n.rev)
                objectName: "mood-" + card.key
                width: CardLayout.cardWidth
                height: CardLayout.cardHeight
                sourceComponent: card.enough ? full : empty
                Component {
                    id: full
                    CollageCard {
                        name: place.name
                        detail: I18n.trCount("{} track", "{} tracks", place.card.tracks || 0, I18n.rev)
                        covers: place.card.covers || []
                        glyph: Icons.waveSine
                        onOpened: shelf.opened(place.card.key)
                        onPlayed: shelf.played(place.card.key)
                    }
                }
                Component { id: empty; EmptyMood { name: place.name; detail: shelf.waiting } }
            }
        }
    }
}
