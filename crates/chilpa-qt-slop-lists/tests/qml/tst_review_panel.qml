import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Patterns"

// The review: a list with a source's tracks saves as mixed, Create asks the
// name and the description and sends them with the destination, and rows
// move and go out by command.
TestCase {
    id: test
    name: "ReviewPanel"
    when: windowShown
    visible: true
    width: 1000
    height: 900
    property var sent: []
    ReviewPanel { id: review; width: 960; folder: "AI Lists"; onCommand: (action, payload) => test.sent.push({ action: action, payload: payload }) }
    function job(rows) {
        return { phase: "review", run: { mode: "playlist", count: 3, title: "80s Metal Hits", prompt: "metal" }, rows: rows, missing: [{ title: "Gone", artist: "Nobody" }], totals: { in: 1, out: 2 } }
    }
    readonly property var library: [{ title: "A", artist: "X", origin: "model", source: "local" }, { title: "B", artist: "Y", origin: "similar", source: "local" }]
    function init() { sent = []; review.mixed = false; review.tab = 0 }

    function save() {
        findChild(review, "slopCreate").clicked()
        const dialog = findChild(review, "slopSaveDialog")
        tryVerify(() => dialog.opened)
        return dialog
    }
    function test_a_list_of_library_tracks_saves_local_and_one_with_a_source_saves_mixed() {
        review.job = job(library)
        compare(review.target, "local")
        let dialog = save()
        compare(sent.length, 0, "nothing is written before the name and description are asked")
        compare(findChild(dialog, "slopSaveName").text, "80s Metal Hits")
        compare(findChild(dialog, "slopSaveDescription").text, "metal", "the request, to keep or change")
        findChild(dialog, "slopSaveName").text = "Mine"
        findChild(dialog, "slopSaveDescription").text = "For the road"
        findChild(dialog, "slopSaveConfirm").clicked()
        compare(JSON.stringify(sent[0]), JSON.stringify({ action: "create", payload: { target: "local", title: "Mine", description: "For the road" } }))
        tryVerify(() => !dialog.visible)
        review.job = job(library.concat([{ title: "C", artist: "Z", origin: "plugin", source: "com.test.cloud", ref: "t:1" }]))
        compare(review.target, "mixed", "a source's track cannot go into a local playlist")
        dialog = save()
        findChild(dialog, "slopSaveConfirm").clicked()
        compare(sent[1].payload.target, "mixed")
    }
    function test_a_playlist_needs_a_name() {
        review.job = job(library)
        const dialog = save()
        findChild(dialog, "slopSaveName").text = "  "
        verify(!findChild(dialog, "slopSaveConfirm").enabled)
        dialog.close()
    }
    function test_rows_move_and_go_out_by_command() {
        review.job = job(library)
        const first = findChild(review, "slopRow0")
        verify(!findChild(first, "slopUp").enabled)
        findChild(first, "slopDown").clicked()
        compare(JSON.stringify(sent[0]), JSON.stringify({ action: "move", payload: { row: 0, to: 1 } }))
        findChild(findChild(review, "slopRow1"), "slopRemove").clicked()
        compare(JSON.stringify(sent[1]), JSON.stringify({ action: "remove", payload: { row: 1 } }))
        verify(!findChild(findChild(review, "slopRow1"), "slopDown").enabled, "the last row cannot go lower")
    }
    function test_quality_says_dsd_by_its_multiple() {
        review.job = job([{ title: "A", artist: "X", origin: "model", source: "local", quality: { codec: "dsf", bits: 1, rate: 5644800 } },
            { title: "B", artist: "Y", origin: "model", source: "local", quality: { codec: "flac", bits: 24, rate: 96000 } }])
        compare(findChild(review, "slopRow0").format(review.rows[0].quality), "DSD128")
        compare(findChild(review, "slopRow1").format(review.rows[1].quality), "FLAC 24/96")
    }
    function test_asking_again_shows_only_when_something_was_filled() {
        review.job = job([library[0]])
        verify(!findChild(review, "slopAgainFill").visible)
        review.job = job(library)
        verify(findChild(review, "slopAgainFill").visible)
    }
    function test_a_saved_list_offers_a_new_request_instead_of_create() {
        review.job = Object.assign(job(library), { saved: { ref: "7", playlist: 7 } })
        verify(findChild(review, "slopSaved").visible)
        findChild(review, "slopNew").clicked()
        compare(sent[0].action, "reset")
    }
}
