// hot-path: one per row of a plugin collection of tracks, recycled while it scrolls.
import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"

// A track of a collection, drawn on the columns of the Tracks sheet so it
// lines up with TrackSheetHeader: its number, title, artist, album, time and
// quality as Tracks shows them, then the heart and the menu. A click
// activates the row, a double click plays it, a right click asks for the menu.
Item {
    id: track

    required property var entry
    required property int rowIndex
    required property string plugin
    required property TrackColumns cols
    property bool playing: false
    property bool selected: false
    // Off where the plugin keeps no favorites: the heart's cell stays empty.
    property bool favorites: true
    // A favorite write on its way: the heart waits, as the grid's does.
    property bool favoriteBusy: false
    // Its list is being prepared to play from it: the row waits, as a pending heart does.
    property bool working: false

    readonly property bool rich: cols.rich
    readonly property bool favorite: entry.favorite === true
    // What TrackRowFacts reads off a Tracks row; this list carries no format,
    // bit depth, sample rate, stars or plays.
    readonly property var facts: ({cols: cols, rich: rich, inViewport: true, tier: entry.quality_tier || 0,
        quality: entry.quality_label || "", qualityDetail: "", format: "", bitDepth: 0, sampleRate: 0,
        rating: 0, ratingPreview: 0, plays: "", duration: entry.duration_ms > 0 ? clock(entry.duration_ms) : ""})

    // The list's drag (TrackDrag), where its tracks may be taken to the queue or a playlist.
    property var drag: null

    signal activated()
    signal played()
    signal menuRequested(real x, real y)
    signal favoriteRequested(bool on)
    // The artist's or the album's page, from its name.
    signal referenceRequested(string reference)

    // A track's length as Tracks writes it (chilpa-api format::clock):
    // "3:32", or "1:02:03" past the hour.
    function clock(ms) {
        const s = Math.floor(ms / 1000), two = (n) => (n < 10 ? "0" : "") + n
        return s >= 3600 ? Math.floor(s / 3600) + ":" + two(Math.floor(s / 60) % 60) + ":" + two(s % 60)
                         : Math.floor(s / 60) + ":" + two(s % 60)
    }

    width: cols.width
    height: rich ? Metrics.rowRich : Metrics.rowCompact
    // Nothing of it plays now: dimmed, as QBZ and Tracks dim it.
    opacity: entry.available === false ? Metrics.disabledOpacity : 1

    ListRowSurface {
        anchors.fill: parent
        radius: track.rich ? Metrics.radiusCard : Metrics.radiusRow
        rowIndex: track.rowIndex
        hovered: hover.hovered
        selected: track.selected
        emphasized: track.playing && track.rich
        edge: track.playing && !Prefs.animatedIndicator
    }
    HoverHandler { id: hover }
    // The body, under the cells so the heart and the menu keep their clicks.
    // A click only picks a track, so it keeps the arrow.
    TrackDragArea {
        anchors.fill: parent
        cursorShape: track.working ? Qt.BusyCursor : Qt.ArrowCursor
        drag: track.drag
        row: track.rowIndex
        movable: track.entry.available !== false
        title: track.entry.title || ""; about: [track.entry.artist, track.entry.album]
        onTapped: (mouse) => mouse.button === Qt.RightButton ? track.menuRequested(mouse.x, mouse.y) : track.activated()
        onDoubleClicked: (mouse) => { if (mouse.button === Qt.LeftButton && !track.working) track.played() }
    }

    TrackRowLead {
        x: track.cols.moveX
        width: track.cols.move + track.cols.index
        height: parent.height
        gutter: track.cols.move
        stacked: track.rich
        number: track.rowIndex + 1
        showNumber: track.cols.showIndex && !track.working
        columns: track.cols
        playing: track.playing
        selected: track.selected
    }

    // In the number's place while the list is prepared; built only then.
    Loader {
        active: track.working
        x: Math.round(track.cols.indexX + (track.cols.index - Metrics.iconSm) / 2) // derived: centred in the number's cell
        y: Math.round((track.height - Metrics.iconSm) / 2) // derived: centred in the row
        sourceComponent: BusyMark { objectName: "collectionPreparing"; clock: Pulse; size: Metrics.iconSm; color: Theme.color.textSecondary }
    }

    // Only a rich row with covers builds one, as in Tracks.
    Loader {
        active: track.cols.art > 0
        x: track.cols.artX
        anchors.verticalCenter: parent.verticalCenter
        sourceComponent: ArtTile {
            objectName: "collectionArt"
            width: Metrics.artRow
            height: Metrics.artRow
            radius: Metrics.radiusArtSmall
            source: NativePages.referenceCoverOverride(track.plugin, track.entry.ref || "", Library.remoteArtRev)
                || (track.entry.image ? Sources.art(track.plugin, track.entry.image, Library.remoteArtRev) : "")
            tint: track.rowIndex
        }
    }

    Column {
        x: track.cols.titleX
        width: Math.max(0, track.cols.titleW - Metrics.gap12)
        anchors.verticalCenter: parent.verticalCenter
        CreditedTitle {
            width: parent.width
            title: track.entry.title || ""
            explicitContent: track.entry.explicit === true
            titleSize: track.rich ? Type.bodyLarge : Type.row
            titleWeight: track.rich ? Type.medium : Type.regular
        }
        Text {
            width: parent.width
            visible: track.rich && !track.cols.sheet
            text: track.entry.artist || ""
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.meta
            color: Theme.color.textSecondary
        }
    }
    Text {
        objectName: "collectionArtist"
        x: track.cols.artistX
        width: track.cols.artistW - Metrics.gap12
        visible: width > 0
        anchors.verticalCenter: parent.verticalCenter
        text: track.entry.artist || ""
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: Type.row
        font.underline: artistLink.containsMouse
        color: Theme.color.textPrimary
        // The painted name only; without a ref its clicks go to the row.
        MouseArea {
            id: artistLink
            width: Math.min(parent.contentWidth, parent.width)
            height: parent.height
            enabled: !!track.entry.artist_ref
            hoverEnabled: enabled
            cursorShape: Qt.PointingHandCursor
            onClicked: track.referenceRequested(track.entry.artist_ref)
        }
    }
    Text {
        objectName: "collectionAlbum"
        x: track.cols.albumX
        width: track.cols.albumW - Metrics.gap12
        visible: width > 0
        anchors.verticalCenter: parent.verticalCenter
        text: track.entry.album || ""
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: Type.row
        font.underline: albumLink.containsMouse
        color: track.rich ? Theme.color.textSecondary : Theme.color.textPrimary
        // The painted name only; without a ref its clicks go to the row.
        MouseArea {
            id: albumLink
            width: Math.min(parent.contentWidth, parent.width)
            height: parent.height
            enabled: !!track.entry.album_ref
            hoverEnabled: enabled
            cursorShape: Qt.PointingHandCursor
            onClicked: track.referenceRequested(track.entry.album_ref)
        }
    }

    // Quality and time where Tracks puts them, from the kit's own cells.
    TrackRowFacts { row: track.facts }

    // The heart as Tracks draws it (TrackRowEnd): the whole cell, as tall as
    // the row, a hover square no taller than a compact row and no square
    // behind a favorite.
    Item {
        objectName: "collectionFavorite"
        x: track.cols.moreX
        width: track.cols.favorite
        height: parent.height
        visible: track.favorites && width > 0
        Rectangle {
            anchors.centerIn: parent
            width: Metrics.button24
            height: Math.min(width, parent.height)
            radius: Metrics.radiusItem
            visible: heart.containsMouse
            color: Theme.color.stateHover
        }
        Icon {
            anchors.centerIn: parent
            visible: !track.favoriteBusy
            glyph: track.favorite ? Icons.heartFilled : Icons.heart
            filled: track.favorite
            size: Metrics.iconSm
            color: track.favorite ? Theme.color.favorite : heart.containsMouse ? Theme.color.textPrimary : Theme.color.textTertiary
        }
        MouseArea {
            id: heart
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: track.favoriteBusy ? Qt.BusyCursor : Qt.PointingHandCursor
            readonly property string tip: track.favorite ? I18n.tr("Remove from favorites", I18n.rev) : I18n.tr("Add to favorites", I18n.rev)
            onContainsMouseChanged: containsMouse ? TipState.show(tip, heart) : TipState.hide(heart)
            onTipChanged: if (containsMouse) TipState.show(tip, heart)
            onClicked: if (!track.favoriteBusy) track.favoriteRequested(!track.favorite)
        }
    }
    // The menu as Tracks draws it: a 24 px button in the middle of its cell.
    IconButton {
        objectName: "collectionMore"
        x: track.cols.moreX + track.cols.favorite + track.cols.remove + (Metrics.rowAction - width) / 2 // derived: centred in the menu's cell
        anchors.verticalCenter: parent.verticalCenter
        size: Metrics.button24
        glyph: Icons.dots
        tip: I18n.tr("More", I18n.rev)
        onClicked: { const at = mapToItem(track, 0, height); track.menuRequested(at.x, at.y) }
    }
}
