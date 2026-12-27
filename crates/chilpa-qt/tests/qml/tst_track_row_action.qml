import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Components"
import "../../../chilpa-qt-kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What a screen adds to every row: one action at the row's end, for the row
// under the pointer or the cursor and in the track's menu, and a note beside
// its title.
TestCase {
    id: test
    name: "TrackRowAction"
    when: windowShown
    visible: true
    width: 960; height: 400

    TrackListModel {
        id: tracks
        property string chosen: "[1]"
        function chosenTrackIdsJson(row) { return chosen }
    }
    Component { id: maker; TrackList { width: 900; height: 300; model: tracks } }
    SignalSpy { id: acted; signalName: "rowActed" }

    function init() {
        tracks.clear()
        tracks.chosen = "[1]"
        tracks.lastAction = ""
        for (let row = 0; row < 3; ++row)
            tracks.append({rowKind: 0, number: row + 1, position: "", title: "Track " + row, artist: "Artist", album: "Album", duration: "3:00", plays: 0,
                quality: "", tier: 0, playing: false, selected: false, headerLabel: "", headerMeta: "", art: "", available: true, trackId: row + 1})
    }
    function open(settings) {
        const list = createTemporaryObject(maker, test, settings)
        list.rows.forceLayout()
        waitForRendering(list)
        acted.target = list
        acted.clear()
        return list
    }
    function cell(list, row) { return findChild(list.rows.itemAtIndex(row), "trackRowAction") }
    function action() { return { text: "Not this one", glyph: Icons.x } }

    function test_the_action_shows_on_the_row_under_the_pointer_and_acts_on_it() {
        const list = open({rowAction: action()}), item = list.rows.itemAtIndex(1)
        verify(cell(list, 1) !== null, "the row has a place for it")
        verify(!cell(list, 1).visible && !cell(list, 2).visible)
        mouseMove(list.rows, 60, item.y + item.height / 2)
        tryCompare(cell(list, 1), "visible", true)
        verify(!cell(list, 2).visible, "only there")
        const at = cell(list, 1).mapToItem(list.rows, cell(list, 1).width / 2, item.height / 2)
        mouseMove(list.rows, at.x, at.y)
        tryCompare(TipState, "text", "Not this one")
        mouseClick(list.rows, at.x, at.y)
        compare(acted.count, 1)
        compare(acted.signalArguments[0][0], 1)
        compare(tracks.lastAction, "", "nothing else happened to the row")
    }
    function test_the_menu_has_it_for_one_track_and_not_for_several() {
        const list = open({rowAction: action()}), menu = findChild(list, "trackMenu")
        verify(menu !== null)
        menu.show(2, 100, 20)
        tryCompare(menu, "opened", true)
        const found = Array.from(menu.entryItems).find(item => item.entry !== undefined && item.entry.text === "Not this one")
        verify(found)
        waitForRendering(found)
        mouseClick(found, found.width / 2, found.height / 2)
        tryCompare(menu, "visible", false)
        compare(acted.count, 1)
        compare(acted.signalArguments[0][0], 2)
        tracks.chosen = "[1,2]"
        menu.show(2, 100, 20)
        verify(!menu.entries.some(entry => entry.text === "Not this one"))
        menu.close()
    }
    function test_the_row_with_the_cursor_shows_it() {
        const list = open({rowAction: action()})
        list.forceActiveFocus()
        list.cursorRow = 2
        tryCompare(cell(list, 2), "visible", true)
    }
    function test_a_list_without_it_has_no_place_for_it() {
        const list = open({})
        compare(list.columns.remove, 0)
        const menu = findChild(list, "trackMenu")
        menu.show(0, 10, 10)
        verify(!menu.entries.some(entry => entry.act === "row"))
        menu.close()
    }
    function test_a_note_goes_beside_the_title() {
        const list = open({rowNote: id => id === 2 ? "2 copies" : ""})
        const credit = row => findChild(list.rows.itemAtIndex(row), "titleCredit")
        compare(credit(1).text, "2 copies")
        verify(credit(1).visible && !credit(0).visible)
    }
}
