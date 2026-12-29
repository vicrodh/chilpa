import QtQuick
import QtQuick.Controls.Basic
import QtTest
import app.chilpa
import "../../qml/Components"
import "../../../chilpa-qt-kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/PlayingRoutes.js" as PlayingRoutes

// "Go to source" shows the playing track on the list it opens.
TestCase {
    id: test
    name: "GoToPlaying"
    when: windowShown
    visible: true
    width: 1000; height: 500
    Component { id: tracksOf; TrackListModel {} }
    Component { id: listOf; TrackList { width: 1000; height: 400; rich: false } }
    Component {
        id: loaderOf
        Loader { id: late; property var model; width: 1000; height: 400; asynchronous: true; sourceComponent: Component { TrackList { rich: false; model: late.model } } }
    }
    Component {
        id: pageOf
        Flickable {
            property alias model: inner.model
            width: 1000; height: 400; contentHeight: 300 + inner.height
            ScrollBar.vertical: ScrollBar {}
            TrackList { id: inner; y: 300; width: 1000; height: implicitHeight; fitContent: true; viewport: parent.parent; rich: false }
        }
    }
    readonly property string album: JSON.stringify({screen: "album", id: 3, key: ""})

    function init() { failOnWarning(/ReferenceError|TypeError|Binding loop/); Visit.sought = -1; Navigation.visit = 7 }
    function fill(model, count, playing) {
        for (let i = 0; i < count; ++i)
            model.append({trackId: i + 1, rowKind: 0, number: i + 1, title: "Track " + i, artist: "Band", album: "Record", sourceName: "", sourceInfo: "{}", composer: "",
                duration: "3:00", plays: 0, quality: "FLAC", tier: 2, available: true, playing: i === playing, selected: false, headerLabel: "", headerMeta: "", art: "", group: i < count / 2 ? "A" : "B"})
    }
    function make(maker, count, playing) {
        const model = createTemporaryObject(tracksOf, test)
        fill(model, count, playing)
        const made = createTemporaryObject(maker, test, {model: model})
        waitForRendering(made)
        return made
    }
    function rowsOf(made) { return findChild(made, "trackListView") }
    function sees(made, row) {
        const item = rowsOf(made).itemAtIndex(row)
        if (!item) return false
        const y = item.mapToItem(made, 0, 0).y
        return y >= 0 && y + item.height <= made.height
    }

    function test_the_list_that_opens_shows_the_playing_track_data() { return [{tag: "a list", maker: listOf}, {tag: "a page as tall as its rows", maker: pageOf}] }
    function test_the_list_that_opens_shows_the_playing_track(data) {
        PlayingRoutes.openSource(Navigation, Visit, album)
        compare(Navigation.went, ["origin", album])
        const made = make(data.maker, 400, 300)
        tryVerify(() => sees(made, 300))
        compare(Visit.sought, -1, "asked for once")
    }
    function test_a_list_already_open_goes_there_too() {
        const made = make(listOf, 400, 300)
        wait(50)
        verify(!sees(made, 300), "nobody asked")
        PlayingRoutes.openSource(Navigation, Visit, album)
        tryVerify(() => sees(made, 300))
    }
    function test_a_grouped_list_lands_on_a_far_row() {
        const made = make(listOf, 4000, 3500)
        made.rows.section.property = "group"
        PlayingRoutes.openSource(Navigation, Visit, album)
        tryVerify(() => sees(made, 3500))
    }
    // A handler without a parent belongs to nobody: collected while its page loads, it aborts the page's section.
    function test_a_list_that_loads_survives_a_collection() {
        const model = createTemporaryObject(tracksOf, test)
        fill(model, 400, 300)
        for (let i = 0; i < 5; ++i) {
            const loader = createTemporaryObject(loaderOf, test, {model: model})
            for (let turn = 0; turn < 400 && loader.status === Loader.Loading; ++turn) { gc(); wait(0) }
            compare(loader.status, Loader.Ready, "the list loaded")
        }
    }
    function test_scrolling_stops_it_after_a_collection() {
        const model = createTemporaryObject(tracksOf, test, {ready: false})
        fill(model, 100, -1)
        const made = createTemporaryObject(listOf, test, {model: model})
        waitForRendering(made)
        gc(); wait(0); gc()
        PlayingRoutes.openSource(Navigation, Visit, album)
        mouseWheel(made, 300, 200, 0, -120)
        compare(Visit.sought, -1, "the wheel is still heard")
    }
    function test_a_track_in_sight_moves_nothing() {
        const made = make(listOf, 400, 5)
        const before = rowsOf(made).contentY
        PlayingRoutes.openSource(Navigation, Visit, album)
        tryCompare(Visit, "sought", -1)
        wait(100)
        compare(rowsOf(made).contentY, before)
    }
    function test_rows_that_load_late_are_waited_for() {
        PlayingRoutes.openSource(Navigation, Visit, album)
        const model = createTemporaryObject(tracksOf, test, {ready: false})
        const made = createTemporaryObject(listOf, test, {model: model})
        wait(1800)
        compare(Visit.sought, 7, "a list still loading keeps the request")
        fill(model, 400, 300); model.ready = true
        tryVerify(() => sees(made, 300))
    }
    function test_scrolling_stops_it() {
        PlayingRoutes.openSource(Navigation, Visit, album)
        const model = createTemporaryObject(tracksOf, test, {ready: false})
        fill(model, 100, -1)
        const made = createTemporaryObject(listOf, test, {model: model})
        waitForRendering(made)
        mouseWheel(made, 300, 200, 0, -240)
        tryCompare(Visit, "sought", -1)
        fill(model, 400, 300); model.ready = true
        wait(200)
        verify(!sees(made, 400))
    }
    function test_scrolling_after_it_lands_is_left_alone() {
        const made = make(listOf, 400, 300)
        PlayingRoutes.openSource(Navigation, Visit, album)
        tryVerify(() => sees(made, 300))
        for (let i = 0; i < 12; ++i) mouseWheel(made, 300, 200, 0, 480)
        wait(300)
        verify(!sees(made, 300), "it does not come back under the user's hand")
    }
    function test_a_track_that_is_not_listed_only_opens_the_list() {
        const made = make(listOf, 400, -1)
        PlayingRoutes.openSource(Navigation, Visit, album)
        tryCompare(Visit, "sought", -1, 4000)
        compare(rowsOf(made).contentY, rowsOf(made).originY)
        // The filter that hid it is gone much later: nothing moves by itself.
        rowsOf(made).model.setProperty(300, "playing", true)
        rowsOf(made).model.ready = false; rowsOf(made).model.ready = true
        wait(100)
        verify(!sees(made, 300))
    }
    function test_a_search_and_another_page_ask_for_nothing() {
        const made = make(listOf, 400, 300)
        PlayingRoutes.openSource(Navigation, Visit, JSON.stringify({screen: "search", query: "band"}))
        compare(Visit.sought, -1)
        Visit.sought = 9
        wait(100)
        verify(!sees(made, 300), "another visit's request is not this list's")
    }
}
