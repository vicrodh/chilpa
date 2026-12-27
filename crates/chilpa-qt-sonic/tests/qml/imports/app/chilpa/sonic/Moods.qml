pragma Singleton
import QtQuick

// Moods' bridge for the tests: it keeps what it was asked, in order, and says
// what a test sets.
QtObject {
    property string face: "{}"
    property bool working: false
    property string question: ""
    property var asked: []
    property int looks: 0
    property int watching: 0
    property int visits: 0
    signal arrived(int visit, string moods, string seeds)
    signal failed(int visit)
    signal filled(int visit, string moods, string seeds)

    function note(what) { asked = asked.concat([what]) }
    function reset() { face = "{}"; working = false; question = ""; asked = []; looks = 0 }
    function look() { looks++ }
    function watch(shown) { watching += shown ? 1 : -1 }
    function act(action) { note(action) }
    function accept(question) { note("accept:" + question) }
    function decline(question) { note("decline:" + question) }
    function open() { note("open"); return ++visits }
    function leave(visit) { note("leave:" + visit) }
    function play(track, key) { note("play:" + (track || key)) }

    // What the bridge says of each state, as `Moods::document` writes it.
    function say(name, line, more) {
        face = JSON.stringify(Object.assign({ face: name, on: true, line: Object.assign({ title: "", detail: "", share: null, failed: false, buttons: [] }, line),
            tracks: { done: 340, total: 27797, played: 2264, played_done: 340, on_servers: 0 } }, more || {}))
    }
    readonly property var names: [["mood.sad", "Melancholic"], ["mood.relaxed", "Relaxed"], ["mood.aggressive", "Intense"], ["mood.happy", "Happy"], ["mood.party", "Party"]]
    function cards(counts) {
        return JSON.stringify(names.map((mood, at) => ({ key: mood[0], name: mood[1], tracks: counts[at], enough: counts[at] >= 20, covers: [] })))
    }
}
