pragma Singleton
import QtQuick

// What a screen was doing when it was left, for when it is come back to:
// what was typed in it, how far it was scrolled. It lasts as long as the
// window; what should outlast it is a preference, and is kept there.
QtObject {
    property var kept: ({})
    // Every visit keeps a place, so places alone are bounded: past a thousand, the one kept
    // longest ago goes. Each is stamped as it is kept; only a new one looks for the oldest.
    property var stamps: ({})
    property int places: 0; property real clock: 0
    onKeptChanged: { stamps = ({}); places = 0 }
    function recall(name, otherwise) { return kept[name] === undefined ? otherwise : kept[name] }
    function keep(name, value) { kept[name] = value }
    function place(name, value) {
        if (stamps[name] === undefined && ++places > 1000) {
            let oldest = ""; for (const other in stamps) if (oldest === "" || stamps[other] < stamps[oldest]) oldest = other
            delete stamps[oldest]; delete kept[oldest]; --places
        }
        kept[name] = value; stamps[name] = ++clock
    }
    // The live scroll memories. A page that moves its own view tells them, and so a place on its
    // way goes no further; a page whose content for a new key has come says so.
    property var memories: []
    function near(item, outer) { for (let up = item; up; up = up.parent) if (up === outer) return true; return false }
    function memoriesOf(view) { return memories.filter(memory => view && memory.viewport && (near(view, memory.viewport) || near(memory.viewport, view))) }
    function moved(view) { for (const memory of memoriesOf(view)) memory.release() }
    function loaded(view) { for (const memory of memoriesOf(view)) memory.loaded() }
}
