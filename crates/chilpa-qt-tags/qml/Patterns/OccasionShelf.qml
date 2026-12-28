import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "../Components"

// The occasion lists: playlists the library writes from a rule over tags,
// so a track tagged later joins on its own. A card opens its playlist or
// plays it; its menu edits the rule or keeps what it holds today as a
// playlist of its own.
Column {
    id: shelf
    // {playlist, name, count, covers, ...rule}.
    property var lists: []
    signal change(var list)
    signal copied(string note)

    spacing: Metrics.gap12

    function copy(list) {
        const name = I18n.trArgs("{} ({})", [list.name, Qt.formatDate(new Date(), Qt.locale().dateFormat(Locale.ShortFormat))], I18n.rev)
        const done = JSON.parse(Tags.copyList(list.playlist, name) || "{}")
        Playlists.rev += 1
        copied(done.error || I18n.trArgs("Saved as “{}”", [name], I18n.rev))
    }

    SectionTitle { width: shelf.width; text: I18n.tr("Occasion lists", I18n.rev) }
    CardGrid {
        id: grid
        width: shelf.width
        Repeater {
            model: shelf.lists
            delegate: CollageCard {
                id: card
                required property var modelData
                objectName: "occasionCard" + modelData.playlist
                width: grid.card
                name: modelData.name
                detail: I18n.trCount("{} track", "{} tracks", modelData.count, I18n.rev)
                covers: modelData.covers || []
                canPlay: modelData.count > 0
                onOpened: Navigation.go("playlist", modelData.playlist)
                onPlayed: Playlists.play(modelData.playlist, false)
                HoverHandler { id: over }
                ToolButton {
                    id: more
                    objectName: "occasionMore" + card.modelData.playlist
                    anchors { right: parent.right; top: parent.top; margins: Metrics.gap6 }
                    opacity: over.hovered || activeFocus || card.activeFocus || menu.opened ? 1 : 0
                    round: true
                    tone: "overlay"
                    glyph: Icons.dots
                    tip: I18n.tr("More", I18n.rev)
                    subject: card.modelData.name
                    onClicked: menu.open()
                    Menu {
                        id: menu
                        objectName: "occasionMenu"
                        y: more.height
                        entries: [
                            { text: I18n.tr("Edit the list", I18n.rev) },
                            { text: I18n.tr("Save as playlist", I18n.rev) }
                        ]
                        onChosen: index => index === 0 ? shelf.change(card.modelData) : shelf.copy(card.modelData)
                    }
                }
            }
        }
    }
}
