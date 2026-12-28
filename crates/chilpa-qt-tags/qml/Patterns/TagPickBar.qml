import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// What the pick selects: the tags, how many tracks carry all of them and
// how long they run, and what can be done with them.
Rectangle {
    id: bar
    // The picked words: {id, label}.
    property var picked: []
    property int count: 0
    property string length
    signal saveAsList()
    signal clear()

    readonly property var ids: picked.map(tag => tag.id)
    readonly property string names: picked.map(tag => tag.label).join(" + ")

    implicitHeight: line.implicitHeight + Metrics.gap10 * 2 // derived: padding above and below
    radius: Metrics.radiusPanel
    color: Theme.color.surfaceRaised
    border.color: Theme.color.strokeHairline

    Flow {
        id: line
        anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: Metrics.gap14; rightMargin: Metrics.gap10 }
        spacing: Metrics.gap8
        Text {
            objectName: "tagPickNames"
            width: Math.min(implicitWidth, line.width)
            height: Metrics.pillHeight
            verticalAlignment: Text.AlignVCenter
            text: bar.names
            textFormat: Text.PlainText
            elide: Text.ElideRight
            color: Theme.color.accent
            font.pixelSize: Type.body
            font.weight: Type.semibold
        }
        Text {
            objectName: "tagPickCount"
            height: Metrics.pillHeight
            verticalAlignment: Text.AlignVCenter
            text: I18n.trCount("{} track", "{} tracks", bar.count, I18n.rev) + " · " + bar.length
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
            font.features: { "tnum": 1 }
        }
        PagePill {
            objectName: "tagPickPlay"
            text: I18n.tr("Play", I18n.rev)
            glyph: Icons.playerPlayFilled
            kind: "primary"
            enabled: bar.count > 0
            onClicked: Tags.play(JSON.stringify(bar.ids), false)
        }
        PagePill {
            text: I18n.tr("Shuffle", I18n.rev)
            glyph: Icons.arrowsShuffle
            enabled: bar.count > 0
            onClicked: Tags.play(JSON.stringify(bar.ids), true)
        }
        PagePill {
            objectName: "tagPickSave"
            text: I18n.tr("Save as occasion list", I18n.rev)
            kind: "ghost"
            onClicked: bar.saveAsList()
        }
        PagePill {
            objectName: "tagPickLibrary"
            text: I18n.tr("Show in Library", I18n.rev)
            kind: "ghost"
            onClicked: {
                // The query names the tag as it is kept, not as it is shown.
                Library.applyQuery(bar.picked.map(tag => "tag:\"" + tag.name.replace(/"/g, "\\\"") + "\"").join(" "))
                Navigation.go("library", 0)
            }
        }
        PagePill {
            text: I18n.tr("Clear", I18n.rev)
            kind: "ghost"
            onClicked: bar.clear()
        }
    }
}
