pragma Singleton
import QtQuick

// The smart playlists' bridge for the tests: it keeps what it was asked, in
// order, and answers from what a test sets. There are none unless a test
// says so.
QtObject {
    property int rev: 0
    property double shown: 0
    property bool loading: false
    property string page: ""
    property int evaluated: 0
    property string weekly: "[]"
    function lookWeekly() { note("weekly") }
    property var asked: []
    property var lists: []
    property var kept: ({})
    property string answer: '{"id": 9, "error": ""}'
    property var parts: ({
        fields: [
            { key: "genre", label: "Genre", names: true, choices: [], operators: [{ key: "is", label: "is", asks: "text" }, { key: "in", label: "is any of", asks: "text_list" }, { key: "is_empty", label: "is empty", asks: "none" }] },
            { key: "year", label: "Year", names: false, choices: [], operators: [{ key: "eq", label: "is", asks: "int" }, { key: "between", label: "is between", asks: "int_range" }] },
            { key: "added_at", label: "Added", names: false, choices: [], operators: [{ key: "within_days", label: "in the last", asks: "days" }, { key: "between", label: "is between", asks: "date_range" }, { key: "after", label: "after", asks: "date" }] },
            { key: "duration_sec", label: "Duration", names: false, choices: [], operators: [{ key: "gt", label: "over", asks: "length" }] },
            { key: "sample_rate", label: "Sample rate", names: false, choices: [], operators: [{ key: "gte", label: "at least", asks: "rate" }] },
            { key: "quality", label: "Quality", names: false, choices: [{ key: "cd", label: "CD" }, { key: "hires", label: "Hi-Res" }], operators: [{ key: "is", label: "is", asks: "choice" }, { key: "in", label: "is any of", asks: "choices" }] }],
        sorts: [{ key: "artist", label: "Artist", asc: "A to Z", desc: "Z to A" }, { key: "random", label: "Random", asc: "", desc: "" }],
        templates: [{ key: "recent", name: "Recently added", definition: { version: 1, root: { match_mode: "all", rules: [{ kind: "condition", field: "added_at", op: "within_days", value: { type: "int", value: 30 } }] } } }],
        depth: 2, limits: { rules: 64, tracks: 5000, minutes: 10080, per_artist: 100 } })
    signal previewed(string result)
    signal namesFound(string field, string typed, string names)
    signal frozen(string result)
    signal exported(string result)
    signal editAsked(double id, string rules)
    signal freezeAsked(double id, string name)
    signal deleteAsked(double id, string name)
    signal refused(string reason)
    signal removed(double id)

    property int visits: 0
    function note(what) { asked = asked.concat([what]) }
    function open(id) { note("open:" + id); shown = id; page = ""; return ++visits }
    function leave(visit) { note("leave:" + visit) }
    function refresh() { note("refresh") }
    // While the library is upgraded there is none to read, and nobody is told
    // when there is: changed in place, as the real one changes.
    readonly property var library: ({ away: false })
    function catalog(at) { if (library.away) return "[]"; return JSON.stringify(lists) }
    function stored(id) { return JSON.stringify(kept[id] || { id: 0 }) }
    function editor() { return JSON.stringify(parts) }
    property var tried: ({})
    function preview(rules) { tried = JSON.parse(rules); note("preview") }
    function dropPreview() { note("dropPreview") }
    function findNames(field, typed) { note("names:" + field + ":" + typed) }
    property var written: ({})
    function save(id, name, description, rules) { written = { id: id, name: name, description: description, rules: JSON.parse(rules) }; note("save"); return answer }
    function remove(id) { note("remove:" + id) }
    function setVisible(id, visible) { note("visible:" + id + ":" + visible) }
    function moveBy(id, step) { note("move:" + id + ":" + step) }
    function useList(id, action) { note(action + ":" + id) }
    function freeze(id, name) { note("freeze:" + id + ":" + name) }
    function exportList(id, plain) { note("export:" + id + ":" + plain) }
    function fromQuery(query) { note("query:" + query) }
}
