import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/NaturalOrder.js" as NaturalOrder
import "../Theme"

// Every tag, a column per group and the most used first: what the cloud
// leaves out when it does not fit. A bar under each name says its weight,
// and it shrinks to what the tag shares with the pick.
Row {
    id: bars
    // The facade's words: {id, label, group, value, picked}.
    property var tags: []
    readonly property var groups: ["mine", "mood", "style", "occasion"]
    readonly property real most: Math.max(1, ...tags.map(tag => tag.value))
    readonly property bool picking: tags.some(tag => tag.picked)
    signal toggled(int id)

    spacing: Metrics.gap24

    function title(group) {
        return group === "mood" ? I18n.tr("Mood", I18n.rev) : group === "style" ? I18n.tr("Style", I18n.rev)
             : group === "occasion" ? I18n.tr("Occasion", I18n.rev) : I18n.tr("Mine", I18n.rev)
    }

    Repeater {
        model: bars.groups
        delegate: Column {
            id: column
            required property string modelData
            readonly property var rows: bars.tags.filter(tag => tag.group === modelData).sort((a, b) => b.value - a.value || NaturalOrder.compare(a.label, b.label))
            width: (bars.width - bars.spacing * (bars.groups.length - 1)) / bars.groups.length // derived: four columns and their gaps
            spacing: Metrics.gap2

            Row {
                spacing: Metrics.gap6
                height: Metrics.chipHeight
                Rectangle { width: TagsTheme.dot; height: TagsTheme.dot; radius: TagsTheme.dot / 2; anchors.verticalCenter: parent.verticalCenter; color: TagsTheme.of(column.modelData) } // derived: a round dot
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: bars.title(column.modelData).toUpperCase()
                    color: Theme.color.textTertiary
                    font.pixelSize: Type.label
                    font.weight: Type.semibold
                }
            }
            Repeater {
                model: column.rows
                delegate: Rectangle {
                    id: row
                    required property var modelData
                    objectName: "tagBar" + modelData.id
                    width: column.width
                    height: TagsTheme.barRow
                    radius: Metrics.radiusItem
                    color: modelData.picked ? Theme.color.stateSelected : pointer.hovered ? Theme.color.stateHover : "transparent"
                    opacity: bars.picking && modelData.value <= 0 && !modelData.picked ? TagsTheme.faded : 1
                    Text {
                        anchors { left: parent.left; right: count.left; top: parent.top; margins: Metrics.gap6 }
                        text: row.modelData.label
                        elide: Text.ElideRight
                        color: Theme.color.textPrimary
                        font.pixelSize: Type.row
                        font.weight: row.modelData.picked ? Type.semibold : Type.regular
                    }
                    Text {
                        id: count
                        anchors { right: parent.right; top: parent.top; margins: Metrics.gap6 }
                        text: row.modelData.value > 0 ? row.modelData.value : "–"
                        color: Theme.color.textTertiary
                        font.pixelSize: Type.small
                        font.features: { "tnum": 1 }
                    }
                    Rectangle {
                        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: Metrics.gap6 }
                        height: TagsTheme.bar
                        color: Theme.color.fillField
                        Rectangle {
                            width: parent.width * Math.max(0, row.modelData.value) / bars.most // derived: share of the heaviest
                            height: parent.height
                            color: TagsTheme.of(row.modelData.group)
                            Behavior on width { NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
                        }
                    }
                    HoverHandler { id: pointer; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: bars.toggled(row.modelData.id) }
                }
            }
        }
    }
}
