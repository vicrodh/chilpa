import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Patterns"

// The footer under a finished list: a list with a source's tracks saves as
// mixed, Create asks the name and the description and sends them, a saved
// list offers the way to it, and a correction goes to the model.
TestCase {
    id: test
    name: "ListFooter"
    when: windowShown
    visible: true
    width: 1200
    height: 700
    property var sent: []
    property var played: []
    ListFooter {
        id: footer
        width: 1160
        folder: "AI Lists"
        onCommand: (action, payload) => test.sent.push({ action: action, payload: payload })
        onPlay: queueOnly => test.played.push(queueOnly)
    }
    function job(rows, mode) {
        return { phase: "review", run: { mode: mode || "playlist", count: 3, title: "80s Metal Hits", prompt: "metal", corrections: [] }, rows: rows }
    }
    readonly property var library: [{ title: "A", artist: "X", origin: "model", source: "local" }, { title: "B", artist: "Y", origin: "similar", source: "local" }]
    function init() { sent = []; played = []; footer.mixed = false }
    function save() {
        findChild(footer, "slopCreate").clicked()
        const dialog = findChild(footer, "slopSaveDialog")
        tryVerify(() => dialog.opened)
        return dialog
    }

    function test_a_list_of_library_tracks_saves_local_and_one_with_a_source_saves_mixed() {
        footer.job = job(library)
        compare(footer.target, "local")
        let dialog = save()
        compare(sent.length, 0, "nothing is written before the name and description are asked")
        compare(findChild(dialog, "slopSaveName").text, "80s Metal Hits")
        compare(findChild(dialog, "slopSaveDescription").text, "metal", "the request, to keep or change")
        findChild(dialog, "slopSaveName").text = "Mine"
        findChild(dialog, "slopSaveDescription").text = "For the road"
        findChild(dialog, "slopSaveConfirm").clicked()
        compare(JSON.stringify(sent[0]), JSON.stringify({ action: "create", payload: { target: "local", title: "Mine", description: "For the road" } }))
        tryVerify(() => !dialog.visible)
        footer.job = job(library.concat([{ title: "C", artist: "Z", origin: "catalog", source: "com.test.cloud", ref: "t:1" }]))
        compare(footer.target, "mixed", "a source's track cannot go into a local playlist")
        dialog = save()
        findChild(dialog, "slopSaveConfirm").clicked()
        compare(sent[1].payload.target, "mixed")
    }
    function test_a_playlist_needs_a_name() {
        footer.job = job(library)
        const dialog = save()
        findChild(dialog, "slopSaveName").text = "  "
        verify(!findChild(dialog, "slopSaveConfirm").enabled)
        dialog.close()
    }
    function test_queue_and_play_take_the_whole_list() {
        footer.job = job(library)
        findChild(footer, "slopQueue").clicked()
        findChild(footer, "slopPlay").clicked()
        compare(JSON.stringify(played), JSON.stringify([true, false]))
    }
    function test_a_saved_list_offers_the_way_to_it_and_a_new_request() {
        footer.job = Object.assign(job(library), { saved: { ref: "7", playlist: 7 } })
        verify(findChild(footer, "slopSaved").visible)
        verify(!findChild(footer, "slopCreate").visible, "nothing to create twice")
        findChild(footer, "slopNew").clicked()
        compare(sent[0].action, "reset")
    }
    function test_recommendations_save_as_a_playlist_and_run_again() {
        footer.job = job(library, "songs")
        verify(!findChild(footer, "slopTarget").visible, "songs save as they come")
        compare(findChild(footer, "slopCreate").text, "Save as playlist")
        findChild(footer, "slopRunAgain").clicked()
        compare(sent[0].action, "start")
        compare(sent[0].payload.prompt, "metal")
        footer.job = job(library, "albums")
        verify(!findChild(footer, "slopCreate").visible, "albums are not a playlist")
    }
    function test_a_correction_goes_to_the_model_and_earlier_ones_stay_in_sight() {
        footer.job = Object.assign(job(library), { run: Object.assign(job(library).run, { corrections: ["no ballads"] }) })
        verify(findChild(footer, "slopRefineSaid").text.indexOf("no ballads") > 0)
        const field = findChild(footer, "slopRefineText")
        verify(!findChild(footer, "slopRefine").enabled, "nothing written yet")
        field.text = "only women singers"
        findChild(footer, "slopRefine").clicked()
        compare(JSON.stringify(sent[0]), JSON.stringify({ action: "refine", payload: { text: "only women singers" } }))
        compare(field.text, "", "the field empties once sent")
    }
}
