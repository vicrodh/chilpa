import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// The tracks of a record or a playlist under its row. Here they are asked
// for, as its own page would; and when it cannot be opened, why.
Item {
    id: opened
    property var entry: ({})
    property Flickable viewport: null
    readonly property var place: JSON.parse(Mixtapes.place(entry.id) || "{}")
    readonly property bool ofPlaylist: place.screen === "playlist"
    // One of a plugin opens as its records do, and is still a playlist.
    readonly property bool mixed: entry.kind === "playlist"
    // How high it was when it had its tracks: until they are back it is still
    // that, and what is around it does not jump.
    property real before: 0
    signal laid(real height)
    implicitHeight: said.visible ? Math.max(before, said.height + Metrics.gap8 * 2) : list.height + Metrics.gap8 * 2 // derived: a gap above and below
    onImplicitHeightChanged: if (tracks.count > 0) laid(implicitHeight)

    // On any key the tracks leave, the list they are in would move.
    readonly property var steps: ({ [Qt.Key_Home]: "first", [Qt.Key_End]: "last", [Qt.Key_Up]: "up", [Qt.Key_Down]: "down" })
    Keys.onPressed: event => {
        const step = steps[event.key]
        event.accepted = step !== undefined
        if (step && !(event.modifiers & ~Qt.KeypadModifier)) list.viAction(step)
    }

    // What a source answers of a record or a playlist comes through its detail.
    AlbumDetailModel {
        id: detail
        objectName: "mixtapeDetail"
        preview: true
        albumId: opened.place.screen === "album" ? opened.place.id : 0
        contentRev: Library.contentRev + I18n.rev
        remoteRev: Library.remoteRev + Library.remoteArtRev
    }
    TrackListModel {
        id: tracks
        objectName: "mixtapeTracks"
        kind: opened.ofPlaylist ? "playlist" : "album"
        albumId: opened.ofPlaylist ? opened.place.id : detail.selectedId
        albumPage: opened.ofPlaylist ? 0 : detail.tracksRev
        filterRev: opened.ofPlaylist ? Playlists.rev + Library.contentRev + Library.remoteRev + Library.remoteArtRev : 0
        playingPath: Player.path
    }
    TrackList {
        id: list
        objectName: "mixtapeTrackList"
        y: Metrics.gap8
        x: Metrics.contentX
        width: opened.width - x
        height: implicitHeight
        visible: tracks.count > 0
        fitContent: true
        viewport: opened.viewport
        prefetch: false
        showAlbum: opened.mixed
        showArt: opened.mixed
        sourcePlaylistArt: opened.mixed && !opened.ofPlaylist
        model: tracks
    }
    Text {
        id: said
        objectName: "mixtapeExpandedSaid"
        visible: tracks.count === 0
        x: Metrics.contentX
        y: Metrics.gap8
        width: opened.width - x
        // The detail tells what its source is doing, or why it did not.
        text: opened.place.error || detail.info || (tracks.ready && (opened.ofPlaylist || detail.found) ? I18n.tr("No tracks", I18n.rev) : I18n.tr("Loading…", I18n.rev))
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font.pointSize: Type.meta
        color: Theme.color.textSecondary
    }
}
