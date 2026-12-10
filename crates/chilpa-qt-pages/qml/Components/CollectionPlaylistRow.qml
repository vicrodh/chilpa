// hot-path: one per row of a plugin collection of playlists, recycled while it scrolls.
import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A playlist of a collection, laid out as QBZ's playlists list
// (views/PlaylistListRow.qml): the picture, the name over who made it and how
// many tracks it holds, the play button and the menu. A click anywhere on it
// activates the row; only the play button plays it.
Item {
    id: row

    required property var entry
    required property int rowIndex
    required property string plugin
    property bool playing: false
    property bool selected: false

    signal activated()
    signal played()
    signal menuRequested(real x, real y)
    signal favoriteRequested(bool on)

    height: Metrics.rowPlaylist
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
    // The body, under the cells so the buttons keep their clicks.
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
        anchors.leftMargin: Metrics.gap10
        anchors.rightMargin: Metrics.gap10
        spacing: Metrics.gap12

        ArtTile {
            objectName: "collectionArt"
            anchors.verticalCenter: parent.verticalCenter
            width: Metrics.artRelease
            height: Metrics.artRelease
            radius: Metrics.radiusItem
            source: NativePages.referenceCoverOverride(row.plugin, row.entry.ref || "", Library.remoteArtRev)
                || (row.entry.image ? Sources.art(row.plugin, row.entry.image, Library.remoteArtRev) : "")
            contain: row.entry.art_fit === "contain"
            tint: row.rowIndex
            fallbackGlyph: Icons.playlist
        }

        Column {
            // QBZ's own arithmetic: four gaps for the three between its
            // cells, so its buttons end a gap early.
            width: Math.max(0, cells.width - Metrics.artRelease - 2 * Metrics.button30 - 4 * Metrics.gap12) // derived: PlaylistListRow.qml:156
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                width: parent.width
                text: row.entry.title || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.bestResult
                font.weight: Type.medium
                color: Theme.color.textPrimary
            }
            Text {
                width: parent.width
                visible: text !== ""
                text: [row.entry.artist || row.entry.subtitle || "",
                    row.entry.tracks > 0 ? I18n.trCount("{} track", "{} tracks", row.entry.tracks, I18n.rev) : ""].filter(Boolean).join(" · ")
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.body
                color: Theme.color.textSecondary
            }
        }

        IconButton {
            objectName: "collectionPlay"
            anchors.verticalCenter: parent.verticalCenter
            size: Metrics.button30
            glyph: Icons.playerPlayFilled
            filled: true
            tone: hover.hovered ? "primary" : "secondary"
            tip: I18n.tr("Play now", I18n.rev)
            onClicked: row.played()
        }
        IconButton {
            objectName: "collectionMore"
            anchors.verticalCenter: parent.verticalCenter
            size: Metrics.button30
            glyph: Icons.dots
            tip: I18n.tr("More", I18n.rev)
            onClicked: { const at = mapToItem(row, 0, height); row.menuRequested(at.x, at.y) }
        }
    }
}
