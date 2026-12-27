import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "../Components"

// Records heard lately, to begin with: each opens its page, and the button
// under it the tag editor.
Column {
    id: heard
    property var albums: []
    // Nothing else is offered before them.
    property bool first: true

    spacing: Metrics.gap12
    SectionTitle {
        width: heard.width
        text: heard.first ? I18n.tr("Start with what you've been playing", I18n.rev) : I18n.tr("Or with what you've been playing", I18n.rev)
    }
    CardGrid {
        id: grid
        width: heard.width
        Repeater {
            model: heard.albums
            delegate: Column {
                id: item
                required property var modelData
                objectName: "heard" + modelData.id
                width: grid.card
                spacing: Metrics.gap8
                CollageCard {
                    width: item.width
                    name: item.modelData.title
                    detail: item.modelData.artist
                    covers: item.modelData.covers
                    canPlay: false
                    onOpened: Navigation.go("album", item.modelData.id)
                }
                PagePill {
                    objectName: "heardTag"
                    maximumWidth: item.width
                    glyph: Icons.plus
                    text: I18n.tr("Tag…", I18n.rev)
                    subject: item.modelData.title
                    onClicked: Tags.edit("album", JSON.stringify([item.modelData.id]), true)
                }
            }
        }
    }
}
