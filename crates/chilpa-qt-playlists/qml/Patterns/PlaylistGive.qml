import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import app.chilpa.playlists
import "qrc:/qt/qml/app/chilpa/qml/Components"

// The window's playlist picker, and what is dropped on the sidebar.
//
// Tracks dropped on a playlist of the sidebar go straight to it. The picker
// opens on that playlist only when it already holds some of them, which it
// asks about, or when they could not be added, which it says.
Item {
    id: give
    // Null until the picker is first asked for.
    readonly property PlaylistPickerModal picker: modal.item
    readonly property bool asking: picker !== null && picker.visible
    Deferred { id: modal; sourceComponent: PlaylistPickerModal { onVisibleChanged: if (!visible) Qt.callLater(give.next) } }

    property string tracks: "[]"
    property var target: null
    // Dropped while a source still writes the ones before, or while the picker
    // asks about them: they go next, in order.
    property var waiting: []
    // The tracks of those that wait stay known until their turn.
    function settle() {
        if (waiting.length === 0 && !asking) AddToPlaylist.finish()
        next()
    }
    function next() {
        if (writer.pending || asking || waiting.length === 0) return
        const [tracks, playlist] = waiting[0]
        waiting = waiting.slice(1)
        AddToPlaylist.give(tracks, playlist)
    }

    function ask() {
        modal.need().show(tracks)
        picker.choose(target)
    }
    function fail(message) {
        ask()
        picker.notice = message
        picker.warning = true
    }
    Connections {
        target: AddToPlaylist
        // The first ask builds the picker; from then on it listens itself.
        function onAsked(tracks) { if (give.picker === null) modal.need().show(tracks) }
        function onQueueAsked(named, queue) { if (give.picker === null) modal.need().showQueue(named, queue) }
        function onGiven(tracks, playlist) {
            if (writer.pending || give.asking) { give.waiting = give.waiting.concat([[tracks, playlist]]); return }
            give.tracks = tracks
            give.target = JSON.parse(Playlists.pickerJson(tracks, "")).find((row) => row.playlist.id === playlist && row.accepts === true) || null
            if (give.target === null) return give.settle()
            if (give.target.exact > 0) {
                give.ask()
                give.picker.repeatsFor = give.target
            } else if (playlist < 0) writer.submit(give.target.playlist.source, playlist, "", "", tracks)
            else if (JSON.parse(Playlists.addTrackIds(playlist, tracks, false)).rejected) give.fail(I18n.tr("Could not add tracks to this playlist.", I18n.rev))
            else give.settle()
        }
    }
    PlaylistSourceWrite {
        id: writer
        onFinished: (message, warning) => {
            if (warning) return give.fail(message)
            give.settle()
        }
    }
}
