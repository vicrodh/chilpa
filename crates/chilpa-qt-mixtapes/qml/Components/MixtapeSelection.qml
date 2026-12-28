import QtQuick

// The items of a collection that the listener chose, among those in sight:
// one that a search or a filter hides is not acted on, and is still chosen
// when it comes back.
QtObject {
    id: selection
    property var shown: []
    property bool active: false
    // By id.
    property var picked: ({})
    property double anchor: 0
    readonly property var items: active ? shown.filter(item => picked[item.id] === true) : []
    readonly property var ids: items.map(item => item.id)
    readonly property bool plays: items.some(item => item.available)

    // A click with these keys: Shift goes from the last one to this one, in
    // the order they are seen.
    function take(index, modifiers) {
        const entry = shown[index], from = shown.findIndex(item => item.id === anchor), next = Object.assign({}, picked)
        active = true
        if (modifiers & Qt.ShiftModifier && from >= 0) for (const item of shown.slice(Math.min(from, index), Math.max(from, index) + 1)) next[item.id] = true
        else { next[entry.id] = !next[entry.id]; anchor = entry.id }
        picked = next
    }
    function all() {
        const next = Object.assign({}, picked)
        for (const item of shown) next[item.id] = true
        active = true
        picked = next
    }
    function clear() { active = false; picked = ({}); anchor = 0 }
}
