import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Patterns"

// The head of the review: what the list holds and where it came from, the
// similar ones asked for again, and what was not found, shown on demand.
TestCase {
    id: test
    name: "ReviewPanel"
    when: windowShown
    visible: true
    width: 1000
    height: 900
    property var sent: []
    ReviewPanel { id: review; width: 960; onCommand: (action, payload) => test.sent.push({ action: action, payload: payload }) }
    function job(rows, missing) {
        return { phase: "review", run: { mode: "playlist", count: 3, title: "80s Metal Hits", prompt: "metal" }, rows: rows, missing: missing || [], totals: { in: 1200, out: 3400 } }
    }
    readonly property var library: [{ title: "A", artist: "X", origin: "model", source: "local", duration_ms: 180000 }, { title: "B", artist: "Y", origin: "similar", source: "local", duration_ms: 240000 }]
    function init() { sent = []; review.showMissing = false }

    function test_the_totals_say_how_many_how_long_and_from_where() {
        review.job = job(library)
        const totals = findChild(review, "slopTotals").text
        verify(totals.indexOf("2 tracks") === 0, totals)
        verify(totals.indexOf("7 min") > 0, totals)
        verify(totals.indexOf("all from your library") > 0, totals)
        review.job = job(library.concat([{ title: "C", artist: "Z", origin: "catalog", source: "com.test.cloud", ref: "t:1" }]))
        verify(findChild(review, "slopTotals").text.indexOf("some from your sources") > 0)
    }
    function test_asking_again_shows_only_when_something_was_filled() {
        review.job = job([library[0]])
        verify(!findChild(review, "slopAgainFill").visible)
        review.job = job(library)
        verify(findChild(review, "slopAgainFill").visible)
        findChild(review, "slopAgainFill").clicked()
        compare(sent[0].action, "again")
    }
    function test_what_was_not_found_shows_on_demand() {
        review.job = job(library)
        verify(!findChild(review, "slopShowMissing").visible, "nothing missing, nothing to show")
        review.job = job(library, [{ title: "Gone", artist: "Nobody" }])
        const show = findChild(review, "slopShowMissing")
        verify(show.visible)
        verify(!findChild(review, "slopMissing").visible)
        show.clicked()
        verify(findChild(review, "slopMissing").visible)
    }
}
