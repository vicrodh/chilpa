import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.slop.lists
import "../../qml/Screens"

// The screen chooses its view from the plugin's document, and reads the
// status on its timer only while a request is under way or a command waits.
TestCase {
    id: test
    name: "SlopListsScreen"
    when: windowShown
    visible: true
    width: 1200
    height: 900
    SlopListsScreen { id: page; anchors.fill: parent }
    // A copy taken once: a binding would follow every document shown.
    property var base: null
    function initTestCase() { base = JSON.parse(JSON.stringify(SlopLists.document)) }
    function doc(state, options, pending) {
        return Object.assign({}, base, { state: state, pending: pending === true, options: Object.assign({}, base.options, options || {}) })
    }
    function init() { SlopLists.asked = []; SlopLists.played = [] }

    function test_each_phase_has_its_view() {
        const cases = [[{ phase: "idle" }, {}, "ask"], [{ phase: "idle" }, { connected: false }, "connect"],
            [{ phase: "asking", run: { mode: "playlist" } }, {}, "working"], [{ phase: "short", run: {}, short: { have: 1, want: 2, options: [] } }, {}, "working"],
            [{ phase: "review", run: { mode: "playlist" }, rows: [] }, {}, "review"], [{ phase: "review", run: { mode: "albums" }, rows: [] }, {}, "picks"],
            [{ phase: "refused", refusal: { suggestion: "x" } }, {}, "state"], [{ phase: "error", error: { kind: "key" } }, {}, "state"]]
        for (const [state, options, view] of cases) {
            SlopLists.show(doc(state, options))
            compare(page.view, view, state.phase)
        }
    }
    function test_a_settled_screen_reads_nothing_on_its_own() {
        SlopLists.show(doc({ phase: "review", run: { mode: "playlist" }, rows: [] }))
        verify(!page.working)
        SlopLists.show(doc({ phase: "matching", run: { mode: "playlist" } }))
        verify(page.working)
        SlopLists.show(doc({ phase: "idle" }, {}, true))
        verify(!page.working, "a command in flight is read by the pending flag, not as work")
    }
    function test_a_retry_starts_the_same_request_again() {
        SlopLists.show(doc({ phase: "error", run: { mode: "songs", count: 10, from: { kind: "any" }, only_new: true, prompt: "trip hop" }, error: { kind: "network" } }))
        findChild(page, "slopRetry").clicked()
        compare(SlopLists.asked[0].action, "start")
        compare(JSON.stringify(SlopLists.asked[0].payload), JSON.stringify({ mode: "songs", count: 10, from: { kind: "any" }, only_new: true, prompt: "trip hop" }))
    }
}
