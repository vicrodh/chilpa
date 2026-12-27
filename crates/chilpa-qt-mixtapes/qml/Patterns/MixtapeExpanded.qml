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
    readonly property int rows: tracks.count
    implicitHeight: (said.visible ? said.height : list.height) + Metrics.gap8 * 2 // derived: a gap above and below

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
        y: Metrics.gap8
        x: Metrics.contentX
        width: opened.width - x
        height: implicitHeight
        visible: tracks.count > 0
        fitContent: true
        viewport: opened.viewport
        prefetch: false
        showAlbum: opened.ofPlaylist
        showArt: opened.ofPlaylist
        model: tracks
    }
    Text {
        id: said
        objectName: "mixtapeExpandedSaid"
        visible: tracks.count === 0
        x: Metrics.contentX
        y: Metrics.gap8
        width: opened.width - x
        // Nobody says of a source whether it is still answering or will not.
        text: opened.place.error || (!tracks.ready ? I18n.tr("Loading…", I18n.rev)
            : opened.place.id < 0 ? I18n.tr("Its source has not sent its tracks yet", I18n.rev) : I18n.tr("No tracks", I18n.rev))
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font.pointSize: Type.meta
        color: Theme.color.textSecondary
    }
}
