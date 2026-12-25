import QtQuick
import QtTest
import app.chilpa.playlists
import app.chilpa
import app.chilpa.devices
import app.chilpa.controls
import "../../../chilpa-qt-kit/qml/Theme"
import "../../qml/Components"

TestCase {
    id: test
    name: "RevealPlaying"
    when: windowShown
    visible: true
    width: 960
    height: 300

    TrackListModel { id: tracks; kind: "playlist" }
    TrackList { id: list; anchors.fill: parent; model: tracks }

    Component {
        id: grownPage
        Flickable {
            id: page
            property alias rows: grown
            width: test.width
            height: test.height
            contentHeight: grown.height
            TrackList { id: grown; width: page.width; height: implicitHeight; fitContent: true; viewport: page; model: tracks }
        }
    }

    function cleanup() {
        Navigation.revealPath = ""
        tracks.kind = "playlist"
        list.visible = true
    }

    function fill() {
        tracks.clear()
        list.rows.contentY = 0
        const paths = []
        for (let i = 0; i < 100; ++i) {
            tracks.append({ trackId: i + 1, rowKind: 0, number: i + 1, title: "Track " + i, artist: "Band", album: "Record", sourceName: "", duration: "3:00", plays: 0,
                quality: "FLAC", tier: 2, available: true, playing: false, selected: false, headerLabel: "", headerMeta: "", art: "" })
            paths.push("/music/" + i)
        }
        tracks.paths = paths
        Navigation.revealPath = "/music/80"
        tryCompare(Navigation, "revealPath", "")
        return paths
    }

    function test_the_playing_row_is_selected_and_scrolled_to() {
        const paths = fill()
        compare(tracks.lastAction, "select")
        compare(tracks.lastRow, 80)
        compare(list.cursorRow, 80)
        tryVerify(() => list.rows.contentY > 0)
        const centered = list.rows.contentY
        list.rows.contentY = 0
        tryVerify(() => Math.abs(list.rows.contentY - centered) < 1, 1000)
        tracks.paths = paths.slice().reverse()
        tryCompare(tracks, "lastRow", 19, 1000)
        compare(list.cursorRow, 19)
    }

    function test_the_mouse_wheel_is_not_overridden() {
        fill()
        tryVerify(() => list.rows.contentY > 0)
        const centered = list.rows.contentY
        mouseWheel(list, list.width / 2, list.height / 2, 0, 360)
        tryVerify(() => Math.abs(list.rows.contentY - centered) > 1)
        wait(500)
        verify(Math.abs(list.rows.contentY - centered) > 1)
    }

    function test_the_queue_does_not_take_the_request() {
        fill()
        tracks.kind = "queue"
        tracks.lastAction = ""
        Navigation.revealPath = "/music/80"
        wait(200)
        compare(Navigation.revealPath, "/music/80")
        compare(tracks.lastAction, "")
    }

    function test_a_page_that_grows_with_its_rows_is_scrolled() {
        const paths = fill()
        list.visible = false
        const page = createTemporaryObject(grownPage, test)
        tryVerify(() => page.contentHeight > page.height)
        Navigation.revealPath = paths[80]
        tryCompare(Navigation, "revealPath", "")
        compare(page.rows.cursorRow, 80)
        tryVerify(() => page.contentY > 0)
        tryVerify(() => {
            const row = page.rows.rows.itemAtIndex(80)
            if (!row) return false
            const top = row.mapToItem(page, 0, 0).y
            return top >= 0 && top + row.height <= page.height
        })
    }
}
