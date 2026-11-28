import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The occasion lists: playlists the library writes from a rule over tags,
// so a track tagged later joins on its own. A card opens its playlist; its
// tools edit the rule or keep what it holds today as a playlist of its own.
Column {
    id: shelf
    // The facade's lists: {playlist, name, count, ...rule}.
    property var lists: []
    signal create()
    signal change(var list)
    signal copied(string note)

    spacing: Metrics.gap12

    Text {
        text: I18n.tr("Occasion lists", I18n.rev)
        color: Theme.color.textPrimary
        font.pixelSize: Type.section
        font.weight: Type.heading
    }
    Flow {
        width: shelf.width
        spacing: Metrics.gap16
        Repeater {
            model: shelf.lists
            delegate: Rectangle {
                id: card
                required property var modelData
                objectName: "occasionCard" + modelData.playlist
                width: TagsTheme.card
                height: TagsTheme.card
                radius: Metrics.radiusCard
                color: pointer.hovered ? Theme.color.stateHover : Theme.color.surfacePanel
                border.color: Theme.color.strokeHairline
                Column {
                    anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: Metrics.gap10 }
                    spacing: Metrics.gap2
                    Text {
                        width: parent.width
                        text: card.modelData.name
                        elide: Text.ElideRight
                        color: Theme.color.textPrimary
                        font.pixelSize: Type.body
                        font.weight: Type.medium
                    }
                    Text {
                        width: parent.width
                        text: I18n.trCount("{} track", "{} tracks", card.modelData.count, I18n.rev)
                        color: Theme.color.textTertiary
                        font.pixelSize: Type.meta
                    }
                }
                Row {
                    anchors { right: parent.right; top: parent.top; margins: Metrics.gap4 }
                    visible: pointer.hovered
                    IconButton {
                        tip: I18n.tr("Edit the list", I18n.rev)
                        glyph: Icons.pencil
                        size: Metrics.button26
                        onClicked: shelf.change(card.modelData)
                    }
                    IconButton {
                        objectName: "occasionCopy" + card.modelData.playlist
                        tip: I18n.tr("Save as playlist", I18n.rev)
                        glyph: Icons.playlistAdd
                        size: Metrics.button26
                        onClicked: {
                            const name = I18n.trArgs("{} ({})", [card.modelData.name, Qt.formatDate(new Date(), Qt.locale().dateFormat(Locale.ShortFormat))], I18n.rev)
                            const done = JSON.parse(Tags.copyList(card.modelData.playlist, name) || "{}")
                            Playlists.rev += 1
                            shelf.copied(done.error || I18n.trArgs("Saved as “{}”", [name], I18n.rev))
                        }
                    }
                }
                HoverHandler { id: pointer; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: Navigation.go("playlist", card.modelData.playlist) }
            }
        }
        Rectangle {
            objectName: "occasionNew"
            width: TagsTheme.card
            height: TagsTheme.card
            radius: Metrics.radiusCard
            color: newPointer.hovered ? Theme.color.stateHover : "transparent"
            border.color: Theme.color.strokeFrame
            Column {
                anchors.centerIn: parent
                spacing: Metrics.gap6
                Icon { anchors.horizontalCenter: parent.horizontalCenter; glyph: Icons.plus; size: Metrics.iconMd; color: Theme.color.textSecondary }
                Text { text: I18n.tr("New list", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.row }
            }
            HoverHandler { id: newPointer; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: shelf.create() }
        }
    }
}
