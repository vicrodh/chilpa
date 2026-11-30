import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.slop.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Theme"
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
        const poll = findChild(page, "slopPoll")
        verify(poll.running, "a command in flight is followed")
        SlopLists.show(Object.assign(doc({ phase: "idle" }), { reading: true }))
        verify(poll.running, "the options a command changed are read before it rests")
        SlopLists.show(doc({ phase: "idle" }))
        verify(!poll.running, "and then it rests")
    }
    function test_a_list_always_has_a_way_back_and_its_actions_fixed_below() {
        for (const [mode, name] of [["playlist", "slopHome"], ["songs", "slopPicksHome"]]) {
            SlopLists.asked = []
            SlopLists.show(doc({ phase: "review", run: { mode: mode }, rows: [] }))
            const home = findChild(page, name)
            verify(home && home.visible, mode)
            home.clicked()
            compare(SlopLists.asked[0].action, "reset")
            verify(findChild(page, "slopCreate").visible, "the footer under the " + mode + " list")
        }
        SlopLists.show(doc({ phase: "idle" }))
        verify(!findChild(page, "slopPicksHome").visible, "the start needs no way back")
        verify(!findChild(page, "slopCreate").visible, "nor the footer")
    }
    function test_a_playlist_under_review_is_the_apps_track_list() {
        SlopLists.show(doc({ phase: "review", run: { mode: "playlist" }, rows: [{ title: "A", source: "local", ref: "1" }] }))
        verify(findChild(page, "slopTrackList").visible)
        compare(findChild(page, "slopTracks").kind, "slopLists")
        compare(page.scrollView, findChild(page, "slopTrackList").rows, "page transitions keep the list's place")
        SlopLists.show(doc({ phase: "idle" }))
        verify(!findChild(page, "slopTrackList").visible)
    }
    function test_the_model_shows_always_and_changes_only_for_a_new_request() {
        const models = { models: ["claude-opus-5-5", "claude-sonnet-5-5"] }
        SlopLists.show(doc({ phase: "idle" }, models))
        const pick = findChild(page, "slopModel")
        verify(pick.visible && pick.enabled)
        compare(pick.value, "claude-opus-5-5")
        pick.picked("claude-sonnet-5-5")
        compare(JSON.stringify(SlopLists.asked[0]), JSON.stringify({ action: "model", payload: { model: "claude-sonnet-5-5" } }))
        pick.picked("claude-opus-5-5")
        compare(SlopLists.asked.length, 1, "the model in use is no change")
        SlopLists.show(doc({ phase: "idle" }, models, true))
        verify(pick.visible && !pick.enabled, "not while a request is being sent")
        SlopLists.show(doc({ phase: "asking", run: { mode: "playlist" } }, models))
        verify(pick.visible && !pick.enabled, "not halfway through a request")
        SlopLists.show(doc({ phase: "idle" }, { models: [] }))
        verify(pick.visible && !pick.enabled, "one model in use and no list: nothing to choose")
        compare(pick.value, "claude-opus-5-5")
    }
    function test_a_list_is_the_apps_track_list_with_rows_taken_out_from_their_end() {
        SlopLists.show(doc({ phase: "review", run: { mode: "playlist" }, rows: [{ title: "A", source: "local", ref: "1" }] }))
        const list = findChild(page, "slopTrackList")
        verify(list.removable && list.reorderable)
        SlopLists.show(doc({ phase: "review", run: { mode: "playlist" }, rows: [{ title: "A", source: "local", ref: "1" }] }, {}, true))
        verify(list.removable && list.reorderable, "the columns stay put while the plugin answers")
        const tracks = findChild(page, "slopTracks")
        tracks.clear()
        tracks.append({ title: "A" })
        tracks.append({ title: "B" })
        wait(0)
        const before = SlopLists.refreshed
        tracks.remove(0)
        tryVerify(() => SlopLists.refreshed > before, 1000, "a row taken out from the list is read by the screen at once")
        SlopLists.show(doc({ phase: "idle" }))
    }
    function test_the_footer_stands_above_a_floating_player() {
        SlopLists.show(doc({ phase: "review", run: { mode: "playlist" }, rows: [] }))
        const kept = Metrics.playerSpace
        Metrics.playerSpace = Metrics.playerHeightTall
        tryVerify(() => page.mapFromItem(findChild(page, "slopFooter"), 0, findChild(page, "slopFooter").height).y <= page.height - Metrics.playerHeightTall - Metrics.playerBottom * 2)
        Metrics.playerSpace = 0
        tryVerify(() => Math.abs(page.mapFromItem(findChild(page, "slopFooter"), 0, findChild(page, "slopFooter").height).y - page.height) < 1, 2000, "a docked player has its own room")
        Metrics.playerSpace = kept
        SlopLists.show(doc({ phase: "idle" }))
    }
    function test_clearing_the_history_asks_first() {
        const entries = [{ id: "1", title: "T", mode: "playlist", count: 50, from: { kind: "any" }, prompt: "p", outcome: "kept", created_at: 1 }]
        SlopLists.show(doc({ phase: "idle" }, { recent: entries }))
        findChild(page, "slopClearRecent").clicked()
        const confirm = findChild(page, "slopClearConfirmation")
        tryVerify(() => confirm.opened)
        compare(SlopLists.asked.length, 0, "nothing goes before it is confirmed")
        confirm.confirmed()
        compare(JSON.stringify(SlopLists.asked[0]), JSON.stringify({ action: "forget", payload: { all: true } }))
        confirm.close()
    }
    function test_a_deleted_request_leaves_at_once() {
        const entries = [{ id: "1", title: "T", mode: "playlist", count: 50, from: { kind: "any" }, prompt: "p", outcome: "kept", created_at: 1 },
            { id: "2", title: "U", mode: "playlist", count: 20, from: { kind: "library" }, prompt: "q", outcome: "kept", created_at: 1 }]
        SlopLists.show(doc({ phase: "idle" }, { recent: entries }))
        findChild(page, "slopDelete0").clicked()
        compare(JSON.stringify(SlopLists.asked[0]), JSON.stringify({ action: "forget", payload: { id: "1" } }))
        tryVerify(() => findChild(page, "slopRecentWhere0").text.indexOf("My library") >= 0, 1000, "the second card moves up before Recent is read again")
    }
    function test_run_again_runs_the_same_request() {
        const entry = { id: "1", title: "T", mode: "playlist", count: 50, from: { kind: "sources", sources: ["a", "b"], library: false }, only_new: true, prompt: "metal", outcome: "kept", created_at: 1 }
        SlopLists.show(doc({ phase: "idle" }, { recent: [entry] }))
        findChild(page, "slopAgain0").clicked()
        compare(SlopLists.asked[0].action, "start")
        compare(JSON.stringify(SlopLists.asked[0].payload), JSON.stringify({ mode: "playlist", count: 50, from: entry.from, only_new: true, prompt: "metal" }))
    }
    function test_a_recent_card_says_where_from_and_whether_it_was_saved() {
        const entries = [{ id: "1", title: "T", mode: "playlist", count: 50, from: { kind: "any" }, prompt: "p", outcome: "kept", created_at: 1 },
            { id: "2", title: "U", mode: "playlist", count: 20, from: { kind: "library" }, prompt: "q", outcome: "saved", playlist: "7", created_at: 1 }]
        SlopLists.show(doc({ phase: "idle" }, { recent: entries }))
        tryVerify(() => !!findChild(page, "slopRecentState1"), 1000, "the rows are laid out")
        verify(findChild(page, "slopRecentWhere0").text.indexOf("Any of my sources") >= 0)
        verify(findChild(page, "slopRecentState0").text.indexOf("Not saved yet") === 0)
        verify(findChild(page, "slopRecentWhere1").text.indexOf("My library") >= 0)
        verify(findChild(page, "slopRecentState1").text.indexOf("Playlist saved") === 0)
    }
    function test_a_long_recent_scrolls_in_its_own_panel() {
        const entries = []
        for (let i = 0; i < 12; ++i)
            entries.push({ id: String(i), title: "List " + i, mode: "playlist", count: 50, from: { kind: "library" }, prompt: "p" + i, outcome: "kept", created_at: 1 })
        SlopLists.show(doc({ phase: "idle" }, { recent: entries }))
        const rows = findChild(page, "slopRecentRows")
        tryVerify(() => rows.contentHeight > rows.height, 1000, "more rows than the panel shows")
        verify(findChild(page, "slopRecentPanel").height < findChild(page, "slopRecent0").height * (SlopTheme.recentRows + 1), "the page does not grow with Recent")
        rows.positionViewAtEnd()
        tryVerify(() => !!findChild(page, "slopRecent11") && findChild(page, "slopRecent11").visible, 1000, "the last request is reached inside the panel")
        SlopLists.show(doc({ phase: "idle" }))
    }
    function test_a_retry_starts_the_same_request_again() {
        SlopLists.show(doc({ phase: "error", run: { mode: "songs", count: 10, from: { kind: "any" }, only_new: true, prompt: "trip hop" }, error: { kind: "network" } }))
        findChild(page, "slopRetry").clicked()
        compare(SlopLists.asked[0].action, "start")
        compare(JSON.stringify(SlopLists.asked[0].payload), JSON.stringify({ mode: "songs", count: 10, from: { kind: "any" }, only_new: true, prompt: "trip hop" }))
    }
}
