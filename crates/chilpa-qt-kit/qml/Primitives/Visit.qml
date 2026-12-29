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
    // The live scroll memories. A page that moves its own view tells the memory of that view, and so
    // a place on its way goes no further, as when the user moves it.
    property var memories: []
    function near(item, outer) { for (let up = item; up; up = up.parent) if (up === outer) return true; return false }
    // The visit whose list brings the playing track into view, as "Go to source" asks; -1 for none.
    property double sought: -1
    property int moves: 0
    function moved(view) { ++moves; for (const memory of memories) if (view && memory.viewport && (near(view, memory.viewport) || near(memory.viewport, view))) memory.cancel() }
}
