import QtQuick
import app.chilpa.kit
import app.chilpa.drag
import app.chilpa.playlists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Where the sidebar's playlists take tracks dragged from a list: the row under
// the pointer lights up when it takes all of them, and when it does not the
// ghost says why. What each playlist takes is asked once per drag.
DropArea {
    id: drop

    required property ListView rows
    // The playlist under the pointer, and whether it takes the tracks.
    property int playlistId: 0
    property bool accepts: false
    property var verdicts: ({})

    keys: ["chilpa/tracks"]

    function refusal(entry) {
        const verdict = verdicts[entry.playlistId]
        if (verdict === "takes") return ""
        if (verdict === "files") return I18n.tr("Only tracks of the library can go in a playlist.", I18n.rev)
        if (verdict !== "source") return I18n.trArgs("“{}” cannot be changed.", [entry.name], I18n.rev)
        return I18n.trArgs("“{}” only takes tracks from {}. To mix sources, save its tracks to a mixed playlist.", [entry.name, entry.sourceName], I18n.rev)
    }
    function look(ghost, x, y) {
        const host = rows.itemAtIndex(rows.indexAt(x, y + rows.contentY)), entry = host ? host.entry : null
        const playlist = entry !== null && entry.rowKind === 0
        playlistId = playlist ? entry.playlistId : 0
        ghost.refusal = playlist ? refusal(entry) : ""
        accepts = playlist && ghost.refusal === ""
    }
    onEntered: (event) => {
        landed.stop()
        const drag = event.source.drag
        if (drag.verdicts === null) drag.verdicts = JSON.parse(TrackDrop.playlists(event.source.tracks))
        verdicts = drag.verdicts
        look(event.source, event.x, event.y)
    }
    onPositionChanged: (event) => look(event.source, event.x, event.y)
    onExited: { if (drag.source) drag.source.refusal = ""; playlistId = 0 }
    onDropped: (event) => {
        look(event.source, event.x, event.y)
        // Refused or not, it was dropped here: the list it came from moves nothing.
        event.accept(Qt.CopyAction)
        if (!accepts) { playlistId = 0; return }
        AddToPlaylist.give(event.source.tracks, playlistId)
        landed.restart()
    }
    // The row stays lit a moment, to say where they went.
    Timer { id: landed; interval: Motion.poll; onTriggered: drop.playlistId = 0 }
}
