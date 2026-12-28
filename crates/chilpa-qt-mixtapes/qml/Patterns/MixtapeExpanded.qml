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
    // Asked again when what was there leaves the library: it has no tracks to
    // wait for then, and this tells why.
    property int asked: 0
    readonly property var place: { asked; return JSON.parse(Mixtapes.place(entry.id) || "{}") }
    // The next turn: a place that changes loses the record it had too, and is
    // still being told.
    Timer { id: lost; interval: 0; onTriggered: opened.asked++ }
    readonly property bool ofPlaylist: place.screen === "playlist"
    // One of a plugin opens as its records do, and is still a playlist.
    readonly property bool mixed: entry.kind === "playlist"
    // How high it was when it had its tracks: until they are back, however
    // long its source takes, it is still that, and what is around it does not
    // jump. Once it is known that there are none, or why they do not come, it
    // is as high as what it says.
    property real before: 0
    signal laid(real height)
    implicitHeight: said.visible ? Math.max(before, said.height + Metrics.gap8 * 2) : list.height + Metrics.gap8 * 2 // derived: a gap above and below
    onImplicitHeightChanged: if (tracks.count > 0) laid(implicitHeight)
    readonly property string why: place.error || detail.info
    // The detail tells that its source is being read as it tells that it
    // failed, and tells it again when that changes.
    readonly property bool awaited: place.error === "" && detail.info !== "" && Mixtapes.reads(detail.selectedId)
    readonly property bool none: tracks.count === 0 && tracks.ready && (ofPlaylist || detail.found)
    // The record is found a turn before its tracks are read, and for that
    // long it looks like one that has none.
    Timer { interval: 0; running: said.visible && opened.before > 0 && !opened.awaited && (opened.none || opened.why !== ""); onTriggered: { opened.before = 0; opened.laid(0) } }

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
        onFoundChanged: if (!found) lost.restart()
    }
    TrackListModel {
        id: tracks
        objectName: "mixtapeTracks"
        kind: opened.ofPlaylist ? "playlist" : "album"
        albumId: opened.ofPlaylist ? opened.place.id : detail.selectedId
        albumPage: opened.ofPlaylist ? 0 : detail.tracksRev
        filterRev: opened.ofPlaylist ? Playlists.rev + Library.contentRev + Library.remoteRev + Library.remoteArtRev : 0
        playingPath: Player.path
        // As any other play or queue of the page, it ends the way back.
        onUsed: Mixtapes.movedOn()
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
        text: opened.why || (opened.none ? I18n.tr("No tracks", I18n.rev) : I18n.tr("Loading…", I18n.rev))
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font.pointSize: Type.meta
        color: Theme.color.textSecondary
    }
}
