import QtQuick
import QtTest
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as Kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Where Back returns a list these screens show, as the kit's scroll memory keeps it after QBZ's: the
// place is held for the settle window against rows that load, reset or resize, and lands on what is
// reachable when the window ends; the user's wheel or drag takes it over at once.
TestCase {
    name: "ListPlace"
    when: windowShown
    visible: true
    width: 300; height: 300
    Flickable { id: view; width: 240; height: 200; contentWidth: width; contentHeight: 1800 }
    ListModel { id: source }
    ListModel { id: other }
    ListView { id: rows; width: 240; height: 200; model: source; delegate: Rectangle { width: 240; height: 40 } }
    // The first rows are short and the rest tall: the end estimated from the top is short.
    ListView { id: uneven; z: -1; width: 240; height: 200; model: 200; delegate: Rectangle { required property int index; width: 240; height: index < 30 ? 20 : 80 } }
    Kit.ScrollMemory { id: memory }
    function fill(model, count, tag) { model.clear(); for (let i = 0; i < count; ++i) model.append({row: i, tag: tag}) }
    function back(viewport, key, place) {
        KitPrimitives.Visit.keep(key, place)
        memory.key = ""; memory.settleMs = 2500
        memory.viewport = viewport; memory.key = key
    }
    function init() { fill(source, 60, "a"); rows.model = source; view.contentHeight = 1800 }
    // Where the list stands from its first row: a reset moves a list's origin.
    function at(list) { return list.contentY - list.originY + list.topMargin }
    function reaches(place, message) { tryVerify(() => Math.abs(at(rows) - place) < 1, 1000, (message || "the place") + ": " + at(rows)) }

    function test_a_list_of_uneven_rows_reaches_a_place_near_its_end() {
        back(uneven, "uneven", 13700)
        tryVerify(() => Math.abs(uneven.contentY - uneven.originY - 13700) < 2, 5000, "the place is reached: " + (uneven.contentY - uneven.originY))
    }
    // Left near the end of a page that is shorter now: the place is held for the rows that may come,
    // and the window's end lands on the end.
    function test_a_place_past_the_end_lands_on_the_end_when_the_window_ends() {
        view.contentHeight = 1000
        back(view, "past", 1500)
        memory.settleMs = 100
        verify(memory.armed)
        tryCompare(view, "contentY", 800, 2000, "the end, once the window ends")
        verify(!memory.armed)
        compare(KitPrimitives.Visit.recall("past", -1), 1500, "the place is still what is kept")
    }
    // Rows that are read again inside the window, or a new model, take the place back to where it was.
    function test_a_reset_inside_the_window_returns_to_the_place_data() {
        return [{tag: "rows read again", reset: () => { source.clear(); fill(source, 60, "b") }},
            {tag: "a new model", reset: () => { fill(other, 60, "c"); rows.model = other }}]
    }
    function test_a_reset_inside_the_window_returns_to_the_place(data) {
        back(rows, "reset-" + data.tag, 1200)
        reaches(1200)
        data.reset()
        reaches(1200, "the place comes back")
        verify(memory.armed, "and is held for the rest of the window")
    }
    // The user's wheel or drag inside the window: from then on the place is theirs.
    function test_the_user_s_wheel_or_drag_releases_the_place_data() {
        return [{tag: "wheel", move: () => mouseWheel(rows, 120, 100, 0, 120)},
            {tag: "drag", move: () => mouseDrag(rows, 120, 60, 0, 120)}]
    }
    function test_the_user_s_wheel_or_drag_releases_the_place(data) {
        back(rows, "user-" + data.tag, 1200)
        reaches(1200)
        data.move()
        verify(!memory.armed, "the place is the user's")
        tryVerify(() => !rows.moving)
        verify(at(rows) < 1200, "the view went up: " + at(rows))
        source.clear(); fill(source, 60, "d")
        wait(100)
        verify(at(rows) < 1199, "rows read again do not pull it back: " + at(rows))
    }
    // As the listen list switches queues on one view: another key, as many rows, and that key's own place.
    function test_another_key_on_the_same_view_with_as_many_rows_returns_to_its_place() {
        back(rows, "queue a", 0)
        rows.contentY = rows.originY + 600
        KitPrimitives.Visit.keep("queue b", 1200)
        memory.key = "queue b"
        fill(source, 60, "b")
        wait(300)
        compare(at(rows), 1200, "queue b returns to its place")
        compare(KitPrimitives.Visit.recall("queue a", -1), 600, "and queue a keeps its own")
    }
}
