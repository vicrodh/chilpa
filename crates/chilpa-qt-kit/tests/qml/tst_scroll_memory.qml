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
    ListView { id: rows; width: 240; height: 200; model: source; delegate: Rectangle { width: 240; height: 40 } }
    function init() { memory.enabled = true; memory.viewport = view; memory.key = "first"; view.contentHeight = 1800; memory.pending = -1; memory.settleMs = 2500 }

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
    // Back to a place: a new model sends the view to the top after the place
    // was reached, and the place comes back while its window lasts.
    function test_a_model_reset_inside_the_window_returns_to_the_place() {
        Visit.keep("reset", 1200)
        memory.viewport = rows
        memory.key = "reset"
        tryCompare(rows, "contentY", 1200)
        rows.model = null
        rows.model = source
        tryCompare(rows, "contentY", 1200, 1000, "the reset is undone")
        compare(Visit.recall("reset", -1), 1200, "what is kept is the place meant, not the top")
    }
    function test_the_user_takes_the_place_over_inside_the_window() {
        Visit.keep("takeover", 1200)
        memory.viewport = rows
        memory.key = "takeover"
        rows.model = null
        rows.model = source
        tryCompare(rows, "contentY", 1200)
        mouseWheel(rows, 120, 100, 0, -120)
        tryVerify(() => !rows.moving && rows.contentY > 1200)
        const mine = rows.contentY
        source.append({row: 60})
        wait(50)
        compare(rows.contentY, mine, "more rows do not pull the view back")
        compare(Visit.recall("takeover", -1), mine)
    }
    function test_a_page_that_never_grows_back_lands_on_what_it_reaches_and_saves_again() {
        Visit.keep("shorter", 1500)
        view.contentHeight = 1000
        memory.settleMs = 200
        memory.key = "shorter"
        tryCompare(memory, "pending", -1, 2000, "the window ends")
        compare(view.contentY, 800, "the page lands on what it reaches")
        view.contentY = 300
        compare(Visit.recall("shorter", -1), 300, "and saves again")
    }
    function test_dragging_the_thumb_cancels_pending_restore() {
        Visit.keep("saved", 600)
        memory.key = "saved"
        mousePress(bar.contentItem, bar.contentItem.width / 2, bar.contentItem.height / 2)
        tryCompare(memory, "pending", -1)
        mouseRelease(bar.contentItem, bar.contentItem.width / 2, bar.contentItem.height / 2)
    }
}
