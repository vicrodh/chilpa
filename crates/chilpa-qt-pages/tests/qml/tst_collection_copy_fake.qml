import QtQuick
import QtTest
import app.chilpa.pages

// The fake copy model later collection tests rest on: it filters, groups,
// pages and plays the way the real CollectionCopyModel answers.
TestCase {
    id: test
    name: "CollectionCopyFake"

    Component { id: factory; CollectionCopyModel {} }

    readonly property var fixture: [
        {kind:"track", ref:"track:0", title:"One", artist:"A", album:"X", quality:"lossless", favorite:true},
        {kind:"track", ref:"track:1", title:"Two", artist:"B", album:"X", quality:"hires", favorite:false},
        {kind:"track", ref:"track:2", title:"Three", artist:"A", album:"Y", quality:"lossless", favorite:false},
        {kind:"album", ref:"album:3", title:"Four", artist:"C", album:"Z", quality:"lossy", favorite:false},
        {kind:"track", ref:"track:4", title:"Five", artist:"B", album:"Y", quality:"lossless", favorite:true},
        {kind:"track", ref:"track:5", title:"Six", artist:"A", album:"Z", quality:"hires", favorite:false}
    ]

    function make() {
        return createTemporaryObject(factory, test, {route:"fixture native:base", originals:fixture, active:true})
    }

    function test_choices_come_with_their_counts() {
        const copy = make()
        copy.requestColumn("artist", "", "")
        const result = JSON.parse(copy.columnResult)
        compare(result.field, "artist")
        compare(result.search, "")
        compare(result.cursor, "")
        compare(result.items, [{key:"A", label:"A", count:3}, {key:"B", label:"B", count:2}, {key:"C", label:"C", count:1}])
        compare(result.next, "")
        compare(result.more, false)
        compare(copy.busy, false)
    }

    function test_choices_leave_out_their_own_filter_and_page() {
        const copy = make()
        copy.filters = JSON.stringify({artist:["B"]})
        copy.requestColumn("artist", "", "")
        compare(JSON.parse(copy.columnResult).items.length, 3, "a column ignores its own filter")
        copy.requestColumn("album", "", "")
        compare(JSON.parse(copy.columnResult).items, [{key:"X", label:"X", count:1}, {key:"Y", label:"Y", count:1}])
        copy.choicesPerPage = 2
        copy.requestColumn("artist", "", "")
        const first = JSON.parse(copy.columnResult)
        compare(first.more, true)
        copy.requestColumn("artist", "", first.next)
        const second = JSON.parse(copy.columnResult)
        compare(second.cursor, first.next)
        compare(second.items, [{key:"C", label:"C", count:1}])
        compare(second.more, false)
        copy.requestColumn("artist", "b", "")
        compare(JSON.parse(copy.columnResult).items, [{key:"B", label:"B", count:2}], "the search narrows and is echoed")
        compare(JSON.parse(copy.columnResult).search, "b")
        copy.closeColumn()
        compare(copy.columnResult, "")
    }

    function test_a_filter_narrows_the_rows() {
        const copy = make()
        compare(copy.count, 6)
        const before = copy.revision
        copy.filters = JSON.stringify({artist:["B"]})
        compare(copy.count, 2)
        verify(copy.revision > before)
        const row = JSON.parse(copy.entry(0, copy.revision))
        compare(row.title, "Two")
        compare(row.rowToken, "copy:1")
        compare(row.position, 1)
        compare(JSON.parse(copy.entry(2, copy.revision)), {})
        copy.filters = JSON.stringify({favorite:["true"]})
        compare(copy.count, 2)
        copy.filters = JSON.stringify({favorite:false, artist:["A"]})
        compare(copy.count, 2)
    }

    function test_a_list_play_names_the_row_among_the_filtered_tracks() {
        const copy = make()
        copy.filters = JSON.stringify({artist:["B"]})
        const second = JSON.parse(copy.entry(1, copy.revision))
        verify(copy.prepareListPlay(second.position, second.ref))
        const action = JSON.parse(copy.action)
        compare(action.trackRow, 1)
        compare(action.listed, true)
        compare(action.kind, "track")
        verify(action.lease > 0)
        verify(action.key.length > 0)
        copy.releaseAction()
        compare(copy.action, "{}")
        verify(copy.prepareListPlay(4, "track:9"), "asked, as the real model asks")
        compare(JSON.parse(copy.action), {stale:true})
    }

    function test_a_list_play_before_the_walk_asks_for_the_page() {
        const copy = createTemporaryObject(factory, test, {route:"fixture native:base", originals:fixture, walked:false, active:true})
        compare(copy.loaded, 0)
        compare(copy.complete, false)
        verify(!copy.prepareListPlay(1, "track:1"))
        compare(copy.action, "{}")
    }

    function test_answers_can_wait_for_the_test() {
        const copy = createTemporaryObject(factory, test, {route:"fixture native:base", originals:fixture, answerLater:true, active:true})
        verify(copy.prepareAction("copy:1"))
        compare(copy.busy, true)
        compare(copy.action, "{}")
        copy.settle()
        compare(copy.busy, false)
        compare(JSON.parse(copy.action).ref, "track:1")
        copy.requestColumn("artist", "", "")
        compare(copy.columnResult, "")
        copy.settle()
        compare(JSON.parse(copy.columnResult).items.length, 3)
    }

    function test_the_next_action_can_be_stale() {
        const copy = make()
        copy.staleNext = true
        const before = copy.revision
        verify(copy.prepareAction("copy:1"))
        compare(JSON.parse(copy.action), {stale:true})
        verify(copy.revision > before, "a stale action reads the rows again")
        compare(copy.staleNext, false, "only the next one")
        verify(copy.prepareListPlay(1, "track:1"))
        compare(JSON.parse(copy.action).listed, true)
    }

    function test_an_action_and_its_preview() {
        const copy = make()
        verify(copy.prepareAction("copy:3"))
        const action = JSON.parse(copy.action)
        compare(action.kind, "album")
        compare(action.ref, "album:3")
        verify(copy.pinAction())
        verify(!copy.pinAction(), "a pinned action is not pinned twice")
        copy.releasePreview()
        compare(copy.previewsReleased, 1)
        verify(!copy.prepareAction("row:3"), "only copy tokens")
    }

    function test_hiding_the_page_forgets_the_copy() {
        const copy = make()
        copy.filters = JSON.stringify({artist:["B"]})
        copy.active = false
        compare(copy.count, 0)
        compare(JSON.parse(copy.entry(0, copy.revision)), {})
        copy.active = true
        compare(copy.count, 2)
        compare(copy.calls.filter(call => call[0] === "close").length, 1)
    }
}
