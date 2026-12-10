// hot-path: one per row of a plugin collection of records, recycled while it scrolls.
import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A record of a collection, laid out as QBZ's Library releases list
// (views/AlbumListRow.qml, under views/AlbumListHeader.qml): the cover, the
// title over its artist, then LABEL, QUALITY and YEAR, and the menu. A click
// anywhere on it activates the row, a right click asks for the menu; nothing
// in it plays.
Item {
    id: row

    required property var entry
    required property int rowIndex
    required property string plugin
    property bool playing: false
    property bool selected: false

    // QBZ's overflow cell, a little wider than its button.
    readonly property int overflow: Metrics.button32 + Metrics.gap4

    signal activated()
    // Shared by the four rows; this one never plays: QBZ plays a record from its menu.
    signal played()
    signal menuRequested(real x, real y)
    signal favoriteRequested(bool on)

    height: Metrics.rowRelease
    // Nothing of it plays now: dimmed, as QBZ and Tracks dim it.
    opacity: entry.available === false ? Metrics.disabledOpacity : 1

    ListRowSurface {
        anchors.fill: parent
        radius: Metrics.radiusCard
        rowIndex: row.rowIndex
        hovered: hover.hovered
        selected: row.selected
        edge: row.playing
    }
    HoverHandler { id: hover }
    // The body, under the cells so the menu keeps its clicks.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: Qt.PointingHandCursor
        onClicked: (mouse) => mouse.button === Qt.RightButton ? row.menuRequested(mouse.x, mouse.y) : row.activated()
        // Opened once, as QBZ opens it: the second click of a double click is not another.
        onDoubleClicked: {}
    }

    Row {
        id: cells
        anchors.fill: parent
        anchors.leftMargin: Metrics.gap12
        anchors.rightMargin: Metrics.gap12
        spacing: Metrics.gap12

        Item {
            width: Metrics.colArt
            height: parent.height
            ArtTile {
                objectName: "collectionArt"
                anchors.centerIn: parent
                width: Metrics.artRelease
                height: Metrics.artRelease
                radius: Metrics.radiusRow
                source: NativePages.referenceCoverOverride(row.plugin, row.entry.ref || "", Library.remoteArtRev)
                    || (row.entry.image ? Sources.art(row.plugin, row.entry.image, Library.remoteArtRev) : "")
                contain: row.entry.art_fit === "contain"
                tint: row.rowIndex
                fallbackGlyph: Lucide.imageFallback(row.entry.image_fallback || "")
                fallbackFamily: Lucide.font
            }
        }

        Column {
            width: Math.max(0, cells.width - Metrics.colArt - Metrics.colLabel - Metrics.colQualityWide - Metrics.colYear
                - row.overflow - 5 * Metrics.gap12) // derived: five gaps between six cells
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                width: parent.width
                text: row.entry.title || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.slimTitle
                font.weight: Type.medium
                color: Theme.color.textPrimary
            }
            Text {
                width: parent.width
                visible: text !== ""
                text: row.entry.artist || row.entry.subtitle || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.meta
                color: Theme.color.textSecondary
            }
        }

        Text {
            width: Metrics.colLabel
            anchors.verticalCenter: parent.verticalCenter
            text: row.entry.label || ""
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.meta
            color: Theme.color.textSecondary
        }

        Item {
            width: Metrics.colQualityWide
            height: parent.height
            Row {
                anchors.verticalCenter: parent.verticalCenter
                spacing: Metrics.gap6
                QualityIcon { id: tier; anchors.verticalCenter: parent.verticalCenter; tier: row.entry.quality_tier || 0 }
                Text {
                    width: Math.min(implicitWidth, Metrics.colQualityWide - (tier.visible ? tier.width + Metrics.gap6 : 0))
                    anchors.verticalCenter: parent.verticalCenter
                    text: row.entry.quality_label || ""
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.pointSize: Type.small
                    color: Theme.color.textSecondary
                }
            }
        }

        Text {
            width: Metrics.colYear
            height: parent.height
            text: row.entry.year > 0 ? String(row.entry.year) : ""
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            font.pointSize: Type.meta
            font.features: { "tnum": 1 }
            color: Theme.color.textSecondary
        }

        Item {
            width: row.overflow
            height: parent.height
            IconButton {
                objectName: "collectionMore"
                anchors.centerIn: parent
                size: Metrics.button32
                glyph: Icons.dots
                tip: I18n.tr("More", I18n.rev)
                onClicked: { const at = mapToItem(row, 0, height); row.menuRequested(at.x, at.y) }
            }
        }
    }
}
