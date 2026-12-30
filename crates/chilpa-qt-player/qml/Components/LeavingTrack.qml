import QtQuick
import app.chilpa.controls
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The words of the track that just ended, on their way out of the player.
// They only draw: links, buttons and tooltips belong to what plays now.
Column {
    id: leaving
    // title, artist, album, aiGenerated, origin, glyph, glyphFamily, glyphColor
    property var track: ({})
    property real contextHeight: 0
    property int originSize: Metrics.iconSm
    readonly property real originRoom: track.origin ? Metrics.button26 + Metrics.gap6 : 0 // derived: the button beside the context
    readonly property bool both: !!track.artist && !!track.album
    readonly property real share: Math.max(0, width - originRoom - (both ? dash.implicitWidth + Metrics.gap12 : 0)) / (both ? 2 : 1) // derived: as the player shares its context row
    spacing: Metrics.gap2

    Row {
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: Metrics.gap6
        AdvisoryTitle {
            objectName: "leavingTitle"
            width: Math.min(implicitWidth, Math.max(0, leaving.width - (mark.visible ? mark.width + Metrics.gap6 : 0))) // derived: reserve the quality icon inside the text area
            text: leaving.track.title || ""
            aiGenerated: leaving.track.aiGenerated === true
            elide: Text.ElideRight
            font.pointSize: Type.row
            font.weight: Type.medium
            color: Theme.color.textPrimary
        }
        Icon {
            id: mark
            anchors.verticalCenter: parent.verticalCenter
            visible: !!leaving.track.glyph
            glyph: leaving.track.glyph || ""
            iconFamily: leaving.track.glyphFamily || ""
            size: leaving.track.glyphSize || Metrics.iconNav
            color: leaving.track.glyphColor || Theme.color.textSecondary
        }
    }
    Item {
        width: parent.width
        height: leaving.contextHeight
        Row {
            anchors.centerIn: parent
            height: parent.height
            spacing: Metrics.gap6
            Item {
                visible: leaving.originRoom > 0
                width: Metrics.button26
                height: parent.height
                Icon { anchors.centerIn: parent; glyph: Icons.stack2; size: leaving.originSize; color: Theme.color.textSecondary }
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                visible: text !== ""
                width: Math.min(implicitWidth, leaving.share)
                text: leaving.track.artist || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.small
                color: Theme.color.textSecondary
            }
            Text {
                id: dash
                anchors.verticalCenter: parent.verticalCenter
                visible: leaving.both
                text: "—"
                font.pointSize: Type.small
                color: Theme.color.textSecondary
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                visible: text !== ""
                width: Math.min(implicitWidth, leaving.share)
                text: leaving.track.album || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.small
                color: Theme.color.textSecondary
            }
        }
    }
}
