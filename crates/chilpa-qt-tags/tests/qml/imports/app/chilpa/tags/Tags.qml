pragma Singleton
import QtQuick

// The tags bridge as the tests see it: a few tags, a pick that narrows them,
// a layout that puts every word in a row, and every call it was asked for.
QtObject {
    id: tags

    property int rev: 0
    readonly property var asked: []
    property string moodState: "absent"
    property var all_: [
        { id: 1, label: "Nocturna", name: "Nocturna", group: "mine", uses: 12, word: null },
        { id: 2, label: "Para manejar", name: "Para manejar", group: "occasion", uses: 6, word: null },
        { id: 3, label: "Relaxed", name: "Relaxed", group: "mood", uses: 4, word: "mood.relaxed" }
    ]
    property var lists_: [{ playlist: 40, name: "Road", count: 6, all_of: [1, 2], any_of: [], none_of: [], minutes: null, per_artist: null }]
    property var editorDoc: ({ kind: "tracks", total: 2, tags: [{ id: 1, label: "Nocturna", name: "Nocturna", group: "mine", have: 1, record: 0 }], all: [], suggested: [], mood: false })

    signal editRequested(string kind, string ids, bool focus)
    signal suggested(string doc)
    signal noticed(string note)

    function all(rev) { return JSON.stringify(all_) }
    function cloud(picked, rev) {
        const chosen = JSON.parse(picked)
        asked.push("cloud:" + picked)
        const words = all_.map(tag => Object.assign({}, tag, { value: chosen.length === 0 ? tag.uses : (chosen.indexOf(tag.id) >= 0 ? 6 : tag.id === 3 ? 0 : 2), picked: chosen.indexOf(tag.id) >= 0 }))
        return JSON.stringify({ tags: words, count: chosen.length ? 6 : 0, ms: 360000, length: "6 min" })
    }
    // What the last layout was asked with, measured widths included.
    property var lastPack: []
    function pack(words, width, height) {
        const list = JSON.parse(words)
        asked.push("pack:" + list.length)
        lastPack = list
        let x = 0
        const placed = list.map(word => {
            const box = { id: word.id, x: x, y: 0, width: 80, height: 20, size: word.picked ? 40 : 16, weight: word.picked ? 700 : 500, shown: true, faded: word.value <= 0 && !word.picked }
            x += 90
            return box
        })
        return JSON.stringify({ words: placed, hidden: 1 })
    }
    function play(picked, shuffled) { asked.push("play:" + picked + ":" + shuffled); return true }
    property string submenu: "[]"
    function menu(kind, ids) { return submenu }
    function call(act, kind, ids) { asked.push("call:" + act) }
    function edit(kind, ids, focus) { editRequested(kind, ids, focus) }
    function editor(kind, ids, rev) { return JSON.stringify(editorDoc) }
    function apply(kind, ids, name, tag, on) { asked.push("apply:" + kind + ":" + ids + ":" + name + ":" + tag + ":" + on); return "{}" }
    function acceptWord(kind, ids, key) { asked.push("word:" + key); return "{}" }
    function change(doc) { asked.push("change:" + doc); return "{}" }
    function lists(rev) { return JSON.stringify(lists_) }
    function preview(rule, rev) { asked.push("preview:" + rule); return JSON.stringify({ matched: 6, picked: 4, ms: 900000, length: "15 min" }) }
    function saveList(doc) { asked.push("save:" + doc); return JSON.stringify({ playlist: 41 }) }
    function copyList(playlist, name) { asked.push("copy:" + playlist); return JSON.stringify({ playlist: 42 }) }
    function mood(rev) { return JSON.stringify({ state: moodState, analyzed: moodState === "ready" ? 10 : 0 }) }
    function suggest() { asked.push("suggest") }
    function accept(doc) { asked.push("accept:" + doc); return "{}" }
    function dismiss(doc) { asked.push("dismiss:" + doc); return "{}" }
    function exportTags() { asked.push("export") }
    function importTags() { asked.push("import") }
}
