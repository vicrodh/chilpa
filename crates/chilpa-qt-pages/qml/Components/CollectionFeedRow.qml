// hot-path: one per row of a plugin collection that mixes kinds, recycled while it scrolls.
import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A row of a collection that mixes kinds, laid out as QBZ's Library "All"
// list (views/library/FeedListRow.qml): the cover, the title over who made
// it, the kind, the quality, the favorite mark and the menu. A click
// activates the row; a double click plays a track and nothing else; the play
// mark over the cover plays a track, a record or a playlist.
Item {
    id: row

    required property var entry
    required property int rowIndex
    required property string plugin
    property bool playing: false
    property bool selected: false
    // On where the plugin keeps favorites; off, the heart's cell stays empty.
    property bool favorites: false

    readonly property string kind: entry.kind || ""
    readonly property bool track: kind === "track"
    readonly property bool playable: ["track", "album", "playlist"].includes(kind)
    readonly property bool favorite: entry.favorite === true
    // The five kinds QBZ names; any other names itself.
    readonly property string kindName: ({track: I18n.tr("Track", I18n.rev), album: I18n.tr("Album", I18n.rev),
        artist: I18n.tr("Artist", I18n.rev), playlist: I18n.tr("Playlist", I18n.rev), label: I18n.tr("Label", I18n.rev)})[kind]
        || kind.charAt(0).toUpperCase() + kind.slice(1)
    readonly property string kindGlyph: ({track: Icons.music, playlist: Icons.playlist, artist: Icons.user, label: Icons.building})[kind] || Icons.disc

    signal activated()
    signal played()
    signal menuRequested(real x, real y)
    signal favoriteRequested(bool on)
    // The artist's page, from its name.
    signal referenceRequested(string reference)

    height: Metrics.rowFeed
    // Nothing of it plays now: dimmed, as QBZ and Tracks dim it.
    opacity: entry.available === false ? Metrics.disabledOpacity : 1

    ListRowSurface {
        anchors.fill: parent
        radius: Metrics.radiusItem
        rowIndex: row.rowIndex
        hovered: hover.hovered
        selected: row.selected
        edge: row.playing
    }
    HoverHandler { id: hover }
    // The body, under the cells so the play mark and the menu keep their clicks.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: row.track ? Qt.ArrowCursor : Qt.PointingHandCursor
        onClicked: (mouse) => mouse.button === Qt.RightButton ? row.menuRequested(mouse.x, mouse.y) : row.activated()
        onDoubleClicked: (mouse) => { if (mouse.button === Qt.LeftButton && row.track) row.played() }
    }

    Row {
        id: cells
        anchors.fill: parent
        anchors.leftMargin: Metrics.gap12
        anchors.rightMargin: Metrics.gap12
        spacing: Metrics.gap12

        Item {
            width: Metrics.artFeed
            height: Metrics.artFeed
            anchors.verticalCenter: parent.verticalCenter
            ArtTile {
                id: art
                objectName: "collectionArt"
                anchors.fill: parent
                radius: row.kind === "artist" ? width / 2 : Metrics.radiusArtSmall // derived: an artist is round
                source: NativePages.referenceCoverOverride(row.plugin, row.entry.ref || "", Library.remoteArtRev)
                    || (row.entry.image ? Sources.art(row.plugin, row.entry.image, Library.remoteArtRev) : "")
                contain: row.entry.art_fit === "contain"
                tint: row.rowIndex
                fallbackGlyph: Lucide.imageFallback(row.entry.image_fallback || "")
                fallbackFamily: Lucide.font
            }
            Rectangle {
                anchors.fill: parent
                visible: play.containsMouse
                radius: art.radius
                color: Theme.color.overlayScrim
                Icon { anchors.centerIn: parent; glyph: Icons.playerPlayFilled; filled: true; size: Metrics.overlayIcon; color: Theme.color.overlayInk }
            }
            MouseArea {
                id: play
                objectName: "collectionArtPlay"
                anchors.fill: parent
                enabled: row.playable && row.entry.available !== false
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: row.played()
            }
        }

        Column {
            // QBZ's own arithmetic: six gaps for the five between its cells
            // when the source column is off, so its cells end a gap early.
            width: Math.max(0, cells.width - Metrics.artFeed - Metrics.colKind - Metrics.colQualityWide - Metrics.feedHeart
                - Metrics.button30 - 6 * Metrics.gap12) // derived: FeedListRow.qml:259
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap2
            Text {
                width: parent.width
                text: row.entry.title || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.slimTitle
                font.weight: Type.medium
                color: titleHover.hovered && !row.track ? Theme.color.accent : Theme.color.textPrimary
                HoverHandler { id: titleHover }
            }
            Text {
                objectName: "collectionArtist"
                width: parent.width
                visible: text !== ""
                text: row.entry.artist || row.entry.subtitle || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.meta
                font.underline: artistLink.containsMouse
                color: Theme.color.textSecondary
                // The painted name only; without a ref, or for a subtitle in the
                // artist's place, its clicks go to the row.
                MouseArea {
                    id: artistLink
                    width: Math.min(parent.contentWidth, parent.width)
                    height: parent.height
                    enabled: !!row.entry.artist && !!row.entry.artist_ref
                    hoverEnabled: enabled
                    cursorShape: Qt.PointingHandCursor
                    onClicked: row.referenceRequested(row.entry.artist_ref)
                }
            }
        }

        Row {
            width: Metrics.colKind
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap6
            Icon { anchors.verticalCenter: parent.verticalCenter; glyph: row.kindGlyph; size: Metrics.iconSm; color: Theme.color.textSecondary }
            Text {
                width: Metrics.colKind - Metrics.iconSm - Metrics.gap6
                anchors.verticalCenter: parent.verticalCenter
                text: row.kindName
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.micro
                font.weight: Type.semibold
                font.letterSpacing: Metrics.kindTracking
                color: Theme.color.textSecondary
            }
        }

        Item {
            width: Metrics.colQualityWide
            height: parent.height
            // On the axis QBZ centres its 30 px quality mark on.
            QualityIcon { x: Math.round((Metrics.button30 - width) / 2); anchors.verticalCenter: parent.verticalCenter; tier: row.entry.quality_tier || 0 } // derived: centred on a 30 px axis, on a whole pixel
        }

        // The favorite mark only says, and only where the plugin keeps favorites:
        // a favorite's filled heart in the accent, as QBZ draws it. The cell
        // keeps its width either way, so the menu stays in its column.
        Item {
            width: Metrics.feedHeart
            height: parent.height
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                visible: row.favorites && row.favorite
                glyph: Icons.heartFilled
                filled: true
                size: Metrics.feedHeart
                color: Theme.color.accent
            }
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
