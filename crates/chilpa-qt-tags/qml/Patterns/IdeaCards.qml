import QtQuick
import app.chilpa.kit
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "../Components"

// The moods of somebody who has no tag: each a card to play, and to keep
// under it.
Column {
    id: cards
    property var ideas: []
    property int visit: 0
    // What was answered, by key.
    property var answers: ({})
    signal sent(string key)

    spacing: Metrics.gap12
    SectionTitle { width: cards.width; text: I18n.tr("Start with your moods", I18n.rev); detail: I18n.tr("Play one first. It becomes a tag only if you keep it.", I18n.rev) }
    CardGrid {
        id: grid
        width: cards.width
        Repeater {
            model: cards.ideas
            delegate: Column {
                id: item
                required property var modelData
                objectName: "idea:" + modelData.key
                width: grid.card
                spacing: Metrics.gap8
                CollageCard {
                    id: card
                    objectName: "ideaCard"
                    width: item.width
                    name: item.modelData.label
                    detail: I18n.trCount("{} track", "{} tracks", item.modelData.count, I18n.rev)
                    covers: item.modelData.covers
                    onOpened: played()
                    onPlayed: Tags.playIdea(cards.visit, item.modelData.key)
                    HoverHandler { id: over }
                    ToolButton {
                        objectName: "ideaCardDismiss"
                        anchors { right: parent.right; top: parent.top; margins: Metrics.gap6 }
                        visible: answer.open
                        opacity: over.hovered || activeFocus || card.activeFocus ? 1 : 0
                        round: true
                        tone: "overlay"
                        glyph: Icons.x
                        tip: I18n.tr("Not for me", I18n.rev)
                        subject: item.modelData.label
                        onClicked: answer.send("dismiss")
                    }
                }
                IdeaAnswer {
                    id: answer
                    alone: false
                    idea: item.modelData; visit: cards.visit; result: cards.answers[item.modelData.key] || null
                    widest: item.width
                    onSent: key => cards.sent(key)
                }
            }
        }
    }
}
