import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// Suggestions, one group at a time: nothing is tagged until it is taken.
// The closest come first and start checked; "Not for me" turns the group
// down so it does not come back.
Row {
    id: review
    // The suggestion groups: {key, label, group, reason, count, tracks}.
    property var groups: []
    property int current: 0
    property var unchecked: ({})
    readonly property var group: groups[Math.min(current, groups.length - 1)] || ({})
    readonly property var rows: group.tracks || []
    readonly property var chosen: rows.filter(row => !unchecked[row.id]).map(row => row.id)
    signal back()

    spacing: Metrics.gap16
    onGroupChanged: unchecked = ({})

    function reason(item) {
        return item.reason === "mood" ? I18n.tr("From Mood", I18n.rev)
             : item.reason === "similar" ? I18n.tr("Sounds like the tracks you gave it", I18n.rev)
             : I18n.tr("The same recording, tagged elsewhere", I18n.rev)
    }

    Column {
        width: TagsTheme.reviewSide
        spacing: Metrics.gap4
        PillButton { kind: "ghost"; glyph: Icons.chevronLeft; text: I18n.tr("Tags", I18n.rev); onClicked: review.back() }
        Text {
            visible: review.groups.length === 0
            width: parent.width
            wrapMode: Text.WordWrap
            text: I18n.tr("Nothing to suggest right now.", I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.row
        }
        Repeater {
            model: review.groups
            delegate: Rectangle {
                id: item
                required property var modelData
                required property int index
                objectName: "reviewGroup" + index
                width: parent.width
                height: Metrics.button40
                radius: Metrics.radiusItem
                color: index === review.current ? Theme.color.stateSelected : pick.hovered ? Theme.color.stateHover : "transparent"
                Rectangle { x: Metrics.gap8; anchors.verticalCenter: parent.verticalCenter; width: TagsTheme.dot; height: TagsTheme.dot; radius: TagsTheme.dot / 2; color: TagsTheme.of(item.modelData.group) } // derived: a round dot
                Column {
                    x: Metrics.gap8 * 2 + TagsTheme.dot // derived: after the dot
                    width: parent.width - x - tally.width - Metrics.gap8
                    anchors.verticalCenter: parent.verticalCenter
                    Text { width: parent.width; text: item.modelData.label; elide: Text.ElideRight; color: Theme.color.textPrimary; font.pixelSize: Type.row; font.weight: Type.medium }
                    Text { width: parent.width; text: review.reason(item.modelData); elide: Text.ElideRight; color: Theme.color.textTertiary; font.pixelSize: Type.small }
                }
                Text { id: tally; anchors { right: parent.right; rightMargin: Metrics.gap8; verticalCenter: parent.verticalCenter } text: item.modelData.count; color: Theme.color.textSecondary; font.pixelSize: Type.small }
                HoverHandler { id: pick; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: review.current = item.index }
            }
        }
    }

    Column {
        visible: review.rows.length > 0
        width: review.width - TagsTheme.reviewSide - review.spacing
        spacing: Metrics.gap8
        Row {
            spacing: Metrics.gap8
            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: review.group.label || ""
                color: Theme.color.textPrimary
                font.pixelSize: Type.section
                font.weight: Type.heading
            }
            PillButton {
                objectName: "reviewTake"
                kind: "primary"
                enabled: review.chosen.length > 0
                text: I18n.trCount("Tag {} checked", "Tag {} checked", review.chosen.length, I18n.rev)
                onClicked: Tags.accept(JSON.stringify({ key: review.group.key, tracks: review.chosen }))
            }
            PillButton {
                objectName: "reviewDismiss"
                text: I18n.tr("Not for me", I18n.rev)
                onClicked: Tags.dismiss(JSON.stringify({ key: review.group.key, tracks: review.rows.map(row => row.id) }))
            }
        }
        Repeater {
            model: review.rows
            delegate: Row {
                id: row
                required property var modelData
                spacing: Metrics.gap10
                height: Metrics.button32
                Toggle {
                    anchors.verticalCenter: parent.verticalCenter
                    checked: !review.unchecked[row.modelData.id]
                    onToggled: on => {
                        const next = Object.assign({}, review.unchecked)
                        next[row.modelData.id] = !on
                        review.unchecked = next
                    }
                }
                Text { anchors.verticalCenter: parent.verticalCenter; text: row.modelData.title; color: Theme.color.textPrimary; font.pixelSize: Type.row }
                Text { anchors.verticalCenter: parent.verticalCenter; text: row.modelData.artist; color: Theme.color.textSecondary; font.pixelSize: Type.meta }
            }
        }
        Text {
            visible: (review.group.count || 0) > review.rows.length
            text: I18n.trArgs("{} more not shown", [review.group.count - review.rows.length], I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.meta
        }
    }
}
