pragma Singleton
import QtQuick

// The tags bridge as the tests see it: a few tags, a pick that narrows them,
// a layout that puts every word in a row, and every call it was asked for.
// The cloud and the ideas come by their signals, as from the real one's
// threads; how an answer is left, a test says by emitting `answered`.
QtObject {
    id: tags

    property int rev: 0
    readonly property var asked: []
    property var all_: [
        { id: 1, label: "Nocturna", name: "Nocturna", group: "mine", uses: 12, word: null },
        { id: 2, label: "Para manejar", name: "Para manejar", group: "occasion", uses: 6, word: null },
        { id: 3, label: "Relaxed", name: "Relaxed", group: "mood", uses: 4, word: "mood.relaxed" }
    ]
    property var lists_: [{ playlist: 40, name: "Road", count: 6, all_of: [1, 2], any_of: [], none_of: [], minutes: null, per_artist: null, covers: [] }]
    // The visit that goes on, whether Moods is on, and the page it has.
    property int visit: 0
    property bool moods: false
    property var ideas_: ({ tags: true, moods: false, sections: [], mention: false })
    // Holds the ideas back until `ideasArrived` is called.
    property bool slow: false
    property var editorDoc: ({ kind: "tracks", total: 2, tags: [{ id: 1, label: "Nocturna", name: "Nocturna", group: "mine", have: 1, record: 0 }], all: [], words: [{ key: "mood.relaxed", label: "Relaxed" }, { key: "mood.happy", label: "Happy" }, { key: "mood.sad", label: "Melancholic" }, { key: "mood.party", label: "Party" }, { key: "mood.aggressive", label: "Intense" }] })

    signal editRequested(string kind, string ids, bool focus)
    signal arrived(int visit, string doc)
    signal ideasArrived(int visit, string doc)
    signal answered(int visit, string doc)
    signal noticed(string note)

    function all(rev) { return JSON.stringify(all_) }
    function open(picked) {
        visit += 1
        const of = visit
        Qt.callLater(() => read(of, picked))
        return visit
    }
    function leave(of) { asked.push("leave:" + of); if (of === visit) visit += 1 }
    function read(of, picked) {
        const chosen = JSON.parse(picked)
        asked.push("read:" + picked)
        const words = all_.map(tag => Object.assign({}, tag, { value: chosen.length === 0 ? tag.uses : (chosen.indexOf(tag.id) >= 0 ? 6 : tag.id === 3 ? 0 : 2), picked: chosen.indexOf(tag.id) >= 0 }))
        arrived(of, JSON.stringify({ tags: words, picked: chosen, count: chosen.length ? 6 : 0, ms: 360000, length: "6 min", lists: lists_, moods: moods }))
    }
    function ideas(of) {
        asked.push("ideas")
        if (!slow) ideasArrived(of, JSON.stringify(ideas_))
    }
    function playIdea(of, key) { asked.push("playIdea:" + key) }
    function answerIdea(of, key, what) { asked.push(what + ":" + key) }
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
    function preview(rule, rev) { asked.push("preview:" + rule); return JSON.stringify({ matched: 6, picked: 4, ms: 900000, length: "15 min" }) }
    function saveList(doc) { asked.push("save:" + doc); return JSON.stringify({ playlist: 41 }) }
    function copyList(playlist, name) { asked.push("copy:" + playlist); return JSON.stringify({ playlist: 42 }) }
    function exportTags() { asked.push("export") }
    function importTags() { asked.push("import") }
}
