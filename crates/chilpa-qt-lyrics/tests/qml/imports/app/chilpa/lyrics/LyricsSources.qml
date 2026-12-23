pragma Singleton
import QtQuick
// The sources of the shown lyrics for the tests: a test says what is found.
QtObject {
    property var asked: []
    property var answer: ({ looking: false, failed: false, sources: [] })
    function look(revision) { asked = asked.concat(["look:" + revision]); return true }
    function found() { return JSON.stringify(answer) }
    function choose(revision, source) { asked = asked.concat(["choose:" + revision + ":" + source]); return true }
}
