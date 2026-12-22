import QtQuick
import QtTest
import app.chilpa
import "../../qml/Components"
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as KitUi

// A track of a plugin's collection dragged out: the row lifts sideways, and
// carries nothing until its record is prepared.
TestCase {
    id: test
    name: "CollectionDrag"
    when: windowShown
    visible: true
    width: 1000
    height: 400

    TrackListModel { id: prepared }
    KitUi.TrackColumns { id: columns; width: 600 }
    Item {
        id: list
        width: 600; height: 200
        CollectionTrackRow {
            id: row
            width: 600
            rowIndex: 4
            plugin: "fixture"
            cols: columns
            drag: carry
            entry: ({kind: "track", title: "Song", artist: "Singer", album: "Record", rowToken: "row:4"})
        }
    }
    TrackDrag { id: carry; area: list }
    DragGhost { id: ghost; visible: carry.dragging; source: list; at: carry.pointer; title: carry.title; detail: carry.detail; drag: carry; Component.onCompleted: carry.ghost = this }
    DropArea { id: target; x: 700; width: 300; height: 400; keys: ["chilpa/tracks"]; property string got: ""; onDropped: (event) => { got = event.source.tracks; event.accept(Qt.CopyAction) } }
    SignalSpy { id: lifted; target: carry; signalName: "lifted" }
    SignalSpy { id: clicked; target: row; signalName: "activated" }

    function init() { lifted.clear(); clicked.clear(); target.got = "" }
    function lift() {
        mousePress(row, 200, 10)
        mouseMove(row, 260, 12, -1, Qt.LeftButton)
        mouseMove(row, 800, 100, -1, Qt.LeftButton)
        wait(20)
    }
    function test_a_prepared_track_is_dropped() {
        lift()
        compare(lifted.count, 1)
        compare(carry.pressedRow, 4)
        verify(ghost.visible)
        compare(ghost.title, "Song")
        carry.model = prepared
        carry.take(0)
        wait(20)
        verify(target.containsDrag)
        mouseRelease(row, 800, 100)
        compare(target.got, "[42,43]")
        compare(clicked.count, 0, "the drop is not a click")
    }
    function test_one_still_preparing_drops_nothing() {
        lift()
        verify(!target.containsDrag)
        mouseRelease(row, 800, 100)
        compare(target.got, "")
        verify(!ghost.visible)
    }
    function test_an_upright_drag_and_a_click_stay_the_lists() {
        mousePress(row, 200, 5)
        mouseMove(row, 203, 60, -1, Qt.LeftButton)
        verify(!carry.dragging)
        mouseRelease(row, 203, 10)
        mouseClick(row, 200, 10)
        verify(clicked.count > 0)
    }
}
