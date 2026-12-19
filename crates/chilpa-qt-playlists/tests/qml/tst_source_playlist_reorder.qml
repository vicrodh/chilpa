import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/qml/Screens"

// Editable source playlists allow custom-order reordering on the record page
// when no sort or search filter is active, while read-only ones stay fixed.
TestCase {
    id: test
    name: "SourcePlaylistReorder"
    when: windowShown
    visible: true
    width: 1200
    height: 800

    AlbumScreen { id: screen; width: 1200; height: 800 }

    readonly property var cards: ({
        "-6": {plugin: "fixture", kind: "playlist", title: "Read Only", ref: "playlist:1", editable: false, reorderable: false},
        "-7": {plugin: "fixture", kind: "playlist", title: "Editable List", ref: "playlist:2", editable: true, reorderable: true}
    })

    function shown(item, name) {
        if (item.objectName === name && item.visible) return item
        for (const child of item.children) {
            const found = shown(child, name)
            if (found) return found
        }
        return null
    }

    function test_reorderable_source_playlist_only_reorders_in_custom_order() {
        const kept = Sources.state
        Sources.state = Object.assign({}, kept, {cards: test.cards})
        const detail = findChild(screen, "albumChips").parent.parent.detail
        const rows = findChild(screen, "albumTracks")
        const list = findChild(screen, "trackListView").parent
        detail.selectedId = -7
        tryVerify(() => list.reorderable === true, 1000, "editable source playlist is reorderable in custom order")
        compare(rows.playlistEditable, true)

        const sort = shown(screen, "playlistSort")
        verify(sort)
        sort.picked("title")
        tryVerify(() => list.reorderable === false, 1000, "sorting disables custom reordering")
        sort.picked("custom")
        tryVerify(() => list.reorderable === true, 1000, "custom order restores reordering")

        const field = shown(screen, "albumTrackSearch")
        field.text = "match"
        tryVerify(() => list.reorderable === false, 2000, "search filter disables reordering")
        field.text = ""
        tryVerify(() => list.reorderable === true, 2000, "clearing search restores reordering")

        detail.selectedId = -6
        tryVerify(() => list.reorderable === false, 1000, "read-only source playlist cannot reorder")
        compare(rows.playlistEditable, false)

        detail.selectedId = 0
        Sources.state = kept
    }
}
