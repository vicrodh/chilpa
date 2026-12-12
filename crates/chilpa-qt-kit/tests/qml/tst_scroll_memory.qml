import QtQuick
import QtQuick.Controls.Basic
import QtTest
import "../../qml/Components"
import "../../qml/Primitives"

TestCase {
    name: "ScrollMemory"
    when: windowShown
    visible: true
    width: 300; height: 300
    Flickable {
        id: view; width: 240; height: 200; contentWidth: width; contentHeight: 1800
        ScrollBar.vertical: ViewportScrollBar { id: bar }
    }
    ScrollMemory { id: memory; viewport: view; key: "first" }
    ListView {
        id: headed
        property int headerHeight: 72
        width: 240; height: 200; topMargin: 24; model: 40
        header: Rectangle { width: 240; height: headed.headerHeight }
        delegate: Rectangle { width: 240; height: 32 }
    }
    ListModel { id: source; Component.onCompleted: { for (let i = 0; i < 60; ++i) append({row: i}) } }
    ListModel { id: late }
    ListView { id: rows; width: 240; height: 200; model: source; delegate: Rectangle { width: 240; height: 40 } }
    // The first rows are short and the rest tall: the end estimated from the top is short.
    ListView { id: uneven; z: -1; width: 240; height: 200; model: 200; delegate: Rectangle { required property int index; width: 240; height: index < 30 ? 20 : 80 } }
    function init() { memory.enabled = true; memory.viewport = view; memory.key = "first"; view.contentHeight = 1800; memory.pending = -1; memory.settleMs = 2500; rows.model = source }

    function test_teardown_cannot_replace_the_saved_scroll_with_a_clamped_position() {
        memory.key = "teardown"
        view.contentY = 420
        compare(Visit.recall("teardown", -1), 420)
        memory.enabled = false
        view.contentHeight = view.height
        view.contentY = 0
        wait(20)
        compare(Visit.recall("teardown", -1), 420)
        view.contentHeight = 1800
        memory.enabled = true
        memory.restore()
        tryCompare(view, "contentY", 420)
    }
    function test_an_unchanged_origin_does_not_rewind_a_new_scroll_before_it_is_remembered() {
        memory.key="origin-noise"
        memory.restore()
        wait(20)
        // Qt can notify a numerically noisy origin before contentY observers.
        memory.applying=true
        view.contentY=420
        memory.applying=false
        memory.rebase()
        compare(view.contentY,420)
    }

    function test_a_new_page_keeps_its_header_and_top_margin() {
        memory.viewport = headed
        memory.key = "header"
        wait(20)
        compare(headed.contentY, headed.originY - headed.topMargin,
            "zero means the page's beginning, not an absolute content coordinate")
        verify(headed.headerItem.mapToItem(headed, 0, 0).y >= 0)
    }
    function test_saved_positions_are_relative_to_the_view_origin() {
        headed.forceLayout()
        memory.viewport = headed
        memory.key = "relative"
        wait(20)
        const start = headed.originY - headed.topMargin
        headed.contentY = start + 300
        compare(Visit.recall("relative", -1), 300)
    }
    function test_loading_header_keeps_the_page_at_the_beginning() {
        headed.headerHeight = 280
        memory.viewport = headed
        memory.key = "loading-header"
        wait(30)
        headed.headerHeight = 72
        wait(30)
        compare(headed.contentY, headed.originY - headed.topMargin)
        verify(headed.headerItem.mapToItem(headed, 0, 0).y >= 0)
    }

    function test_restores_a_route_after_delayed_content() {
        memory.pending = -1
        view.contentY = 600
        compare(Visit.recall("first", 0), 600)
        memory.key = "second"
        view.contentHeight = 200
        memory.key = "first"
        wait(20)
        compare(view.contentY, 0)
        view.contentHeight = 1800
        tryCompare(view, "contentY", 600)
    }
    function test_new_route_keeps_manual_scroll() {
        memory.key = "fresh"
        view.contentY = 120
        compare(Visit.recall("fresh", 0), 120)
    }
    // Rows that come long after the page still find the place, kept meanwhile.
    function test_rows_that_come_after_the_window_still_reach_the_place() {
        Visit.keep("late", 1200)
        rows.model = late; late.clear(); memory.settleMs = 100
        memory.viewport = rows; memory.key = "late"
        wait(300)
        compare(Visit.recall("late", -1), 1200, "nothing replaces the place while its rows are on their way")
        for (let i = 0; i < 60; ++i) late.append({row: i})
        tryCompare(rows, "contentY", 1200)
    }
    function test_a_list_of_uneven_rows_reaches_a_place_near_its_end() {
        Visit.keep("uneven", 13700)
        memory.viewport = uneven; memory.key = "uneven"
        tryVerify(() => Math.abs(uneven.contentY - uneven.originY - 13700) < 2, 5000, "the place is reached: " + (uneven.contentY - uneven.originY))
    }
    function test_the_user_takes_the_place_over_inside_the_window() {
        Visit.keep("takeover", 1200)
        memory.viewport = rows
        memory.key = "takeover"
        tryCompare(rows, "contentY", 1200); wait(20)
        mouseWheel(rows, 120, 100, 0, -120)
        tryVerify(() => !rows.moving && rows.contentY > 1200)
        const mine = rows.contentY
        source.append({row: 60})
        wait(50)
        compare(rows.contentY, mine, "more rows do not pull the view back")
        compare(Visit.recall("takeover", -1), mine)
    }
    // Left near the end of a page that is shorter now: the end shows at once, and the place waits.
    function test_a_place_past_the_end_shows_the_end_at_once_and_waits() {
        Visit.keep("past", 1500)
        view.contentHeight = 1000; memory.settleMs = 100; memory.key = "past"
        compare(view.contentY, 800, "the end, at once")
        wait(300)
        compare(Visit.recall("past", -1), 1500, "the place is kept, not the end")
        view.contentHeight = 1800
        tryCompare(view, "contentY", 1500)
    }
    function test_dragging_the_thumb_cancels_pending_restore() {
        Visit.keep("saved", 600)
        memory.key = "saved"
        mousePress(bar.contentItem, bar.contentItem.width / 2, bar.contentItem.height / 2)
        tryCompare(memory, "pending", -1)
        mouseRelease(bar.contentItem, bar.contentItem.width / 2, bar.contentItem.height / 2)
    }
}
