import QtQuick
import QtTest
import app.chilpa
import app.chilpa.playlists
import "qrc:/qt/qml/app/chilpa/qml/Components"
import app.chilpa.drag
import "../../qml/Components"
import "../../qml/Patterns"

// Tracks dragged from a list to the sidebar's playlists: a sideways drag lifts
// them, the playlist that takes them lights up, and one that does not says why.
TestCase {
    id: test
    name: "TrackDragPlaylists"
    when: windowShown
    visible: true
    width: 1000
    height: 500

    TrackListModel { id: tracks }
    SidebarPlaylists { id: sidebar; width: 240; height: 480 }
    Flickable {
        id: page
        x: 260; width: 700; height: 300
        contentHeight: 900
        TrackList { id: list; width: 700; height: implicitHeight; fitContent: true; viewport: page; model: tracks; rich: false }
    }
    PlaylistGive { id: give; anchors.fill: parent }
    readonly property var picker: give.picker

    readonly property var mixed: ({playlist: {id: 7, name: "Mine", writable: true}, accepts: true, exact: 0})
    readonly property var remote: ({playlist: {id: -3, name: "Cloud", source: "com.test.cloud", writable: true}, accepts: false, exact: 0})
    function init() {
        Playlists.fail = false; Playlists.added = ""; Playlists.remoteWrite = []; Playlists.remoteState = ({})
        AddToPlaylist.gave = []; AddToPlaylist.finished = 0
        TrackDrop.verdicts = {7: "takes", "-3": "source"}
        list.reorderable = false; page.contentY = 0
        list.model = null; tracks.clear(); tracks.lastAction = ""; tracks.selectedCount = 0
        for (let i = 1; i <= 5; ++i)
            tracks.append({trackId: 40 + i, rowKind: 0, number: i, title: "Track " + i, artist: "Band", album: "Album", sourceName: "", duration: "3:00", plays: 0,
                quality: "FLAC", tier: 2, available: i !== 5, playing: false, selected: false, headerLabel: "", headerMeta: "", art: ""})
        list.model = tracks
        const base = {folder_id: 0, visible_sidebar: true, track_count: 2, artwork_path: "", covers: [], updated_at: 1}
        Playlists.rows = [mixed, remote]
        Playlists.catalog = {folders: [], playlists: [
            Object.assign({id: 7, name: "Mine", source: "", provider: "Local", mixed: true, custom_position: 0}, base),
            Object.assign({id: -3, name: "Cloud", source: "com.test.cloud", provider: "Cloud", mixed: false, custom_position: 1}, base)]}
        sidebar.setOrder("custom")
        wait(30)
    }
    function cleanup() { if (picker) picker.close(); wait(0) }
    function row(at) {
        const item = findChild(list, "trackListView").itemAtIndex(at)
        return item.mapToItem(test, item.width / 3, item.height / 2)
    }
    function playlist(at) {
        const item = findChild(sidebar, "sidebarPlaylistList").itemAtIndex(at)
        return item.mapToItem(test, item.width / 2, item.height / 2)
    }
    // Presses a row and takes it to a point, without letting go.
    function lift(from, to) {
        mousePress(test, from.x, from.y)
        for (let step = 1; step <= 4; ++step)
            mouseMove(test, from.x + (to.x - from.x) * step / 4, from.y + (to.y - from.y) * step / 4, -1, Qt.LeftButton)
        mouseMove(test, to.x, to.y, -1, Qt.LeftButton)
        wait(20) // the drop areas hear of it a turn later
    }
    function drop(at) { mouseRelease(test, at.x, at.y) }
    function ghost() { return findChild(list, "dragGhost") }
    function edge(at) { return findChild(findChild(sidebar, "sidebarPlaylistList").itemAtIndex(at), "playlistDropEdge") }

    function test_a_playlist_that_takes_them_gets_them() {
        const to = playlist(0)
        lift(row(1), to)
        verify(ghost().visible)
        verify(edge(0).visible, "the playlist under the pointer lights up")
        verify(!edge(1).visible)
        compare(ghost().refusal, "")
        drop(to)
        compare(Playlists.added, "[42,43]")
        compare(AddToPlaylist.finished, 1)
        verify(!give.asking, "nothing had to be asked")
        verify(!ghost().visible)
        tryVerify(() => !edge(0).visible)
    }
    function test_a_source_playlist_refuses_another_source_and_says_why() {
        const to = playlist(1)
        lift(row(1), to)
        verify(findChild(ghost(), "dragRefused").visible)
        verify(findChild(ghost(), "dragRefusal").visible)
        verify(ghost().refusal.includes("Cloud") && ghost().refusal.includes("mixed playlist"))
        verify(!edge(1).visible)
        drop(to)
        compare(AddToPlaylist.gave, [])
        compare(Playlists.added, "")
    }
    function test_one_that_cannot_be_changed_says_so() {
        TrackDrop.verdicts = {7: "closed", "-3": "takes"}
        lift(row(1), playlist(0))
        compare(ghost().refusal, "“Mine” cannot be changed.")
        drop(playlist(0))
        compare(Playlists.added, "")
    }
    function test_files_the_library_lacks_are_refused_as_such() {
        TrackDrop.verdicts = {7: "files", "-3": "files"}
        lift(row(1), playlist(0))
        compare(ghost().refusal, "Only tracks of the library can go in a playlist.")
        drop(playlist(0))
        compare(Playlists.added, "")
    }
    function test_the_playlists_are_asked_once_per_drag() {
        const asked = TrackDrop.asked
        lift(row(1), playlist(0))
        const away = row(3), back = playlist(1)
        mouseMove(test, away.x, away.y, -1, Qt.LeftButton); wait(20)
        mouseMove(test, back.x, back.y, -1, Qt.LeftButton); wait(20)
        verify(ghost().refusal !== "")
        compare(TrackDrop.asked, asked + 1)
        drop(back)
    }
    function test_drops_during_a_write_wait_their_turn() {
        Playlists.rows = [mixed, Object.assign({}, remote, {accepts: true})]
        AddToPlaylist.give("[-9]", -3)
        AddToPlaylist.give("[1]", 7)
        AddToPlaylist.give("[2]", 7)
        compare(Playlists.added, "")
        Playlists.remoteState = {request_id: Playlists.remoteState.request_id, pending: false}
        tryCompare(Playlists, "added", "[2]")
        compare(give.waiting.length, 0)
        verify(!give.asking)
    }
    function test_leaving_a_playlist_takes_its_refusal_back() {
        lift(row(1), playlist(1))
        verify(ghost().refusal !== "")
        const away = row(3)
        mouseMove(test, away.x, away.y, -1, Qt.LeftButton)
        wait(20)
        compare(ghost().refusal, "")
        drop(away)
        compare(AddToPlaylist.gave, [])
        compare(tracks.lastAction, "", "nor is the drop a click")
    }
    function test_an_upright_drag_scrolls_the_page() {
        const from = row(3)
        lift(from, Qt.point(from.x + 2, from.y - 90))
        verify(!ghost().visible)
        tryVerify(() => page.contentY > 0)
        drop(Qt.point(from.x + 2, from.y - 90))
    }
    function test_what_cannot_play_is_not_lifted() {
        lift(row(4), playlist(0))
        verify(!ghost().visible)
        drop(playlist(0))
        compare(AddToPlaylist.gave, [])
    }
    function test_an_ordered_list_dropped_on_the_sidebar_moves_no_row() {
        list.reorderable = true
        wait(30)
        lift(row(1), playlist(1))
        drop(playlist(1))
        verify(tracks.lastAction !== "move")
        lift(row(1), playlist(0))
        drop(playlist(0))
        compare(Playlists.added, "[42,43]")
        verify(tracks.lastAction !== "move")
    }
    function test_repeats_are_asked_about_in_the_picker() {
        Playlists.rows = [Object.assign({}, mixed, {exact: 2})]
        AddToPlaylist.give("[1,2]", 7)
        tryVerify(() => picker !== null && picker.opened)
        compare(picker.trackIdsJson, "[1,2]")
        compare(picker.repeatsFor.exact, 2)
        compare(Playlists.added, "")
    }
    function test_a_source_that_fails_says_so_in_the_picker() {
        Playlists.rows = [Object.assign({}, remote, {accepts: true})]
        AddToPlaylist.give("[-9]", -3)
        compare(Playlists.remoteWrite[1], -3)
        Playlists.remoteState = {request_id: Playlists.remoteState.request_id, pending: false, error: "Try again"}
        tryVerify(() => picker !== null && picker.notice === "Try again")
        verify(picker.warning)
    }
}
