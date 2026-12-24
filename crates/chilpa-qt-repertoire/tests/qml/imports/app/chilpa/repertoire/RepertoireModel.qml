import QtQuick

// The pages' model for the tests: it keeps what it was asked and answers
// when a test says so.
QtObject {
    property string document: ""
    property bool loading: false
    property int count: 0
    property int revision: 0
    property var asked: []
    property var played: []
    property var rows: []
    function request(kind, only) { asked = asked.concat([kind + ":" + only]); loading = true }
    function entry(index, at) { return JSON.stringify(rows[index] || {}) }
    function play(key) { played = played.concat([JSON.parse(key)]) }
    function answer(page, whole) {
        rows = whole || []
        document = JSON.stringify(page)
        revision++
        count = rows.length
        loading = false
    }
}
