import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// Suggestions in short: the groups there are and how many tracks each
// offers. What needs the analyzer is shown only when it is ready; until
// then the card says what it would bring and where to get it.
Rectangle {
    id: card
    // The suggestion groups: {key, label, group, reason, count}.
    property var groups: []
    // The analyzer's state: absent, off, setup or ready.
    property string mood: "absent"
    signal review()

    readonly property bool inviting: mood !== "ready"
    readonly property string inviteText: mood === "absent"
        ? I18n.tr("Install the Mood plugin and its models, and Chilpa suggests moods for your tracks and tags that sound like the ones you use. It all runs on this computer.", I18n.rev)
        : mood === "off" ? I18n.tr("Mood is installed but turned off. Turn it on to get mood suggestions.", I18n.rev)
        : I18n.tr("Mood is on. Download its models and analyze your library to get suggestions.", I18n.rev)

    implicitHeight: body.implicitHeight + Metrics.gap16 * 2 // derived: padding above and below
    radius: Metrics.radiusPanel
    color: Theme.color.surfacePanel
    border.color: Theme.color.strokeHairline

    Column {
        id: body
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: Metrics.gap16 }
        spacing: Metrics.gap8

        Row {
            spacing: Metrics.gap8
            Icon { glyph: Icons.waveSine; size: Metrics.iconSm; color: TagsTheme.mood; anchors.verticalCenter: parent.verticalCenter }
            Text { text: I18n.tr("Suggestions", I18n.rev); color: Theme.color.textPrimary; font.pixelSize: Type.body; font.weight: Type.heading }
        }
        Repeater {
            model: card.groups.slice(0, 4)
            delegate: Row {
                required property var modelData
                width: body.width
                spacing: Metrics.gap8
                Rectangle { width: TagsTheme.dot; height: TagsTheme.dot; radius: TagsTheme.dot / 2; anchors.verticalCenter: parent.verticalCenter; color: TagsTheme.of(modelData.group) } // derived: a round dot
                Text {
                    width: parent.width - TagsTheme.dot - Metrics.gap8 * 2 - tally.width // derived: what the dot and the count leave
                    text: modelData.reason === "similar" ? I18n.trArgs("Sounds like your {}", [modelData.label], I18n.rev)
                        : modelData.reason === "recording" ? I18n.trArgs("{}, on another copy", [modelData.label], I18n.rev) : modelData.label
                    elide: Text.ElideRight
                    color: Theme.color.textPrimary
                    font.pixelSize: Type.row
                }
                Text { id: tally; text: modelData.count; color: Theme.color.textSecondary; font.pixelSize: Type.small; font.features: { "tnum": 1 } }
            }
        }
        Text {
            visible: card.groups.length === 0 && !card.inviting
            width: body.width
            wrapMode: Text.WordWrap
            text: I18n.tr("Nothing to suggest right now.", I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.row
        }
        PillButton {
            objectName: "tagsReview"
            visible: card.groups.length > 0
            text: I18n.tr("Review suggestions", I18n.rev)
            onClicked: card.review()
        }
        Rectangle { visible: card.inviting; width: body.width; height: 1; color: Theme.color.strokeHairline }
        Text {
            objectName: "moodInvite"
            visible: card.inviting
            width: body.width
            wrapMode: Text.WordWrap
            text: card.inviteText
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        PillButton {
            objectName: "moodInviteAction"
            visible: card.inviting
            kind: "primary"
            text: card.mood === "absent" ? I18n.tr("Install Mood", I18n.rev) : card.mood === "off" ? I18n.tr("Turn on Mood", I18n.rev) : I18n.tr("Set up Mood", I18n.rev)
            onClicked: Navigation.goKey("settings", card.mood === "setup" ? "library" : "plugins")
        }
    }
}
