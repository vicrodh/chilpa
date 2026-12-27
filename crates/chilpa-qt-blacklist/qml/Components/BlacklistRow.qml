import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// One entry of the manager, as QBZ draws it (rows/BlacklistRow.qml): 64
// high on the panel's surface, raised under the pointer. An album leads
// with its cover in a rounded square of 48; an artist and a genre with the
// closed eye in a circle of 44. Then the name, the album's artist, the day
// it was hidden and, for a genre, how many subgenres go with it; at the
// right, the x that takes it off. A click anywhere else opens it.
Rectangle {
    id: card
    // "artist", "album" or "genre".
    property string arm: "artist"
    property var row: ({})
    readonly property bool album: arm === "album"
    readonly property int leadSize: album ? BlacklistTheme.cover : BlacklistTheme.portrait
    // An address an image takes as it is, or a file's path.
    readonly property string art: row.artwork || ""
    readonly property bool hovered: bodyArea.containsMouse || removeArea.containsMouse
    signal selectRequested()
    signal removeRequested()

    height: BlacklistTheme.row
    radius: Metrics.radiusPanel
    color: hovered ? Theme.color.surfaceRaised : Theme.color.surfacePanel

    Item {
        id: bodyRegion
        anchors.left: parent.left
        anchors.leftMargin: Metrics.gap16
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.right: removeSlot.left
        anchors.rightMargin: Metrics.gap12
        MouseArea {
            id: bodyArea
            objectName: "blacklistRowBody"
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: card.selectRequested()
        }
        Row {
            anchors.fill: parent
            spacing: Metrics.gap12
            Item {
                id: leadWrap
                width: card.leadSize
                height: parent.height
                Rectangle {
                    anchors.centerIn: parent
                    width: card.leadSize
                    height: card.leadSize
                    radius: card.album ? Metrics.radiusCard : card.leadSize / 2 // derived: a circle
                    color: Theme.color.surfaceRaised
                    Icon {
                        anchors.centerIn: parent
                        glyph: SourceGlyphs.blindEye
                        iconFamily: SourceGlyphs.font
                        size: BlacklistTheme.lead
                        color: Theme.color.textTertiary
                    }
                    ArtTile {
                        visible: card.album && card.art !== ""
                        anchors.fill: parent
                        radius: Metrics.radiusCard
                        edged: false
                        source: card.art === "" ? "" : card.art.indexOf("://") >= 0 ? card.art : LocalPaths.toUrl(card.art)
                    }
                }
            }
            Column {
                width: Math.max(0, bodyRegion.width - leadWrap.width - Metrics.gap12)
                anchors.verticalCenter: parent.verticalCenter
                spacing: Metrics.gap2
                Text {
                    objectName: "blacklistRowName"
                    width: parent.width
                    text: card.row.name || ""
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.reading
                    font.weight: Type.medium
                    color: Theme.color.textPrimary
                }
                Text {
                    visible: card.album
                    width: parent.width
                    text: card.row.artist || ""
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.body
                    color: Theme.color.textSecondary
                }
                Text {
                    width: parent.width
                    text: I18n.trArgs("Added {}", [(card.row.added_at || 0) > 0 ? Qt.formatDate(new Date(card.row.added_at * 1000), Locale.LongFormat) : ""], I18n.rev)
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.body
                    color: Theme.color.textTertiary
                }
                Text {
                    visible: card.arm === "genre" && (card.row.subgenres || 0) > 0
                    width: parent.width
                    text: I18n.trCount("Includes {} subgenre", "Includes {} subgenres", card.row.subgenres || 0, I18n.rev)
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.body
                    font.italic: true
                    color: Theme.color.textTertiary
                }
            }
        }
    }
    Item {
        id: removeSlot
        objectName: "blacklistRowRemove"
        width: BlacklistTheme.remove
        height: BlacklistTheme.remove
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap8
        anchors.verticalCenter: parent.verticalCenter
        Rectangle {
            anchors.fill: parent
            radius: Metrics.radiusCard
            color: Theme.color.statusNegative
            opacity: BlacklistTheme.dangerFill
            visible: removeArea.containsMouse
        }
        Icon {
            anchors.centerIn: parent
            glyph: Icons.x
            size: BlacklistTheme.removeGlyph
            color: removeArea.containsMouse ? Theme.color.favorite : Theme.color.textTertiary
        }
        MouseArea {
            id: removeArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: card.removeRequested()
        }
    }
}
