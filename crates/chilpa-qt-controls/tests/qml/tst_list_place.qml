import QtQuick
import QtTest
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as Kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Where Back returns a list these screens show, as the kit's scroll memory keeps it: rows that come
// long after the page, rows of uneven heights, and a list shorter now than when it was left.
TestCase {
    name: "ListPlace"
    when: windowShown
    visible: true
    width: 300; height: 300
    Flickable { id: view; width: 240; height: 200; contentWidth: width; contentHeight: 1800 }
    ListModel { id: late }
    ListView { id: rows; width: 240; height: 200; model: late; delegate: Rectangle { width: 240; height: 40 } }
    // The first rows are short and the rest tall: the end estimated from the top is short.
    ListView { id: uneven; z: -1; width: 240; height: 200; model: 200; delegate: Rectangle { required property int index; width: 240; height: index < 30 ? 20 : 80 } }
    Kit.ScrollMemory { id: memory }
    function back(viewport, key, place) {
        KitPrimitives.Visit.keep(key, place)
        memory.key = ""; memory.restoredOn = null; memory.settleMs = 100
        memory.viewport = viewport; memory.key = key
    }

    // Rows that come long after the page still find the place, kept meanwhile.
    function test_rows_that_come_after_the_window_still_reach_the_place() {
        late.clear()
        back(rows, "late", 1200)
        wait(300)
        compare(KitPrimitives.Visit.recall("late", -1), 1200, "nothing replaces the place while its rows are on their way")
        for (let i = 0; i < 60; ++i) late.append({row: i})
        tryCompare(rows, "contentY", 1200)
    }
    function test_a_list_of_uneven_rows_reaches_a_place_near_its_end() {
        back(uneven, "uneven", 13700)
        tryVerify(() => Math.abs(uneven.contentY - uneven.originY - 13700) < 2, 5000, "the place is reached: " + (uneven.contentY - uneven.originY))
    }
    // Left near the end of a page that is shorter now: the end shows at once, and the place waits.
    function test_a_place_past_the_end_shows_the_end_at_once_and_waits() {
        view.contentHeight = 1000
        back(view, "past", 1500)
        compare(view.contentY, 800, "the end, at once")
        wait(300)
        compare(KitPrimitives.Visit.recall("past", -1), 1500, "the place is kept, not the end")
        view.contentHeight = 1800
        tryCompare(view, "contentY", 1500)
    }
}
