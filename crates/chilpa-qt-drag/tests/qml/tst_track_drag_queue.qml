import QtQuick
import QtTest
import app.chilpa
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// Tracks dragged from a list to the queue panel land between the two rows
// nearest the pointer, after the one that plays.
TestCase {
    id: test
    name: "TrackDragQueue"
    when: windowShown
    visible: true
    width: 1000
    height: 400

    TrackListModel { id: tracks }
    TrackList { id: list; width: 600; height: 300; model: tracks; rich: false }
    ListModel { id: queued }
    ListView {
        id: queue
        x: 650; width: 300; height: 380
        model: queued
        delegate: Item { required property int index; width: ListView.view.width; height: 40 }
    }
    QueueDropArea { id: area; anchors.fill: queue; rows: queue; firstMovable: () => queued.count > 0 ? 1 : 0 }

    function init() {
        list.model = null; tracks.clear(); queued.clear(); tracks.lastAction = ""; tracks.queuedTo = -2; area.ordered = true
        for (let i = 1; i <= 3; ++i)
            tracks.append({trackId: 40 + i, rowKind: 0, number: i, title: "Track " + i, artist: "Band", album: "Album", sourceName: "", duration: "3:00", plays: 0,
                quality: "FLAC", tier: 2, available: true, playing: false, selected: false, headerLabel: "", headerMeta: "", art: ""})
        list.model = tracks
        for (let i = 0; i < 5; ++i) queued.append({})
        wait(30)
    }
    function dropAt(y) {
        const item = findChild(list, "trackListView").itemAtIndex(1), from = item.mapToItem(test, item.width / 3, item.height / 2)
        mousePress(test, from.x, from.y)
        mouseMove(test, from.x + 40, from.y, -1, Qt.LeftButton)
        mouseMove(test, 700, y, -1, Qt.LeftButton)
        wait(20) // the drop area hears of it a turn later
        const line = findChild(area, "queueInsertLine")
        const seen = line.visible ? line.y + line.height / 2 : -1
        mouseRelease(test, 700, y)
        return seen
    }
    function test_they_land_between_the_rows_nearest_the_pointer() {
        compare(dropAt(85), 80)
        compare([tracks.lastAction, tracks.lastRow, tracks.queuedTo], ["queueAt", 1, 2])
        compare(dropAt(115), 120)
        compare(tracks.queuedTo, 3)
    }
    function test_never_before_what_plays_and_past_the_last_is_the_end() {
        compare(dropAt(5), 40)
        compare(tracks.queuedTo, 1)
        compare(dropAt(350), 200)
        compare(tracks.queuedTo, 5)
    }
    function test_over_the_name_of_what_comes_next_is_before_its_first() {
        queue.spacing = 0
        queued.clear(); queued.append({}); queued.append({})
        queue.section.property = ""
        wait(20)
        compare(dropAt(45), 40)
        compare(tracks.queuedTo, 1)
    }
    function test_an_empty_queue_and_a_narrowed_one_take_them_too() {
        area.ordered = false
        dropAt(85)
        compare(tracks.queuedTo, -1)
        area.ordered = true
        queued.clear()
        dropAt(85)
        compare(tracks.queuedTo, 0)
    }
}
