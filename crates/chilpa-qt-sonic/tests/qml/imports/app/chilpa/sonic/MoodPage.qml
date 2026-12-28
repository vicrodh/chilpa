import QtQuick

// A mood opened, for the tests: what it was asked goes to the `Moods` double,
// and a test gives its answers.
QtObject {
    property string head: ""
    property int changed: 0
    property bool failed: false
    property var twice: ({})
    signal rejected(string title)
    signal refused(string reason)
    signal saved(double playlist)
    signal kept(int tracks)

    function load(track, key) { failed = false; Moods.note("load:" + (track || key)) }
    function leave() { Moods.note("left") }
    function play(shuffled) { Moods.note(shuffled ? "shuffle" : "play") }
    function copies(track) { return twice[track] || 1 }
    function reject(row) { Moods.note("reject:" + row) }
    function undo() { Moods.note("undo") }
    function savePlaylist(name) { Moods.note("save:" + name) }
    function keepAsTag() { Moods.note("tag") }
    function show(title, count, more) { head = JSON.stringify(Object.assign({ gone: false, title: title, count: count, artists: 3, covers: [] }, more || {})); changed++ }
}
