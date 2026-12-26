pragma Singleton
import QtQuick

// The bridge as the tests see it: what it keeps is in memory.
QtObject {
    property bool open: false
    property int beside: 0
    property int first: 0
    property int second: 0
    property string front: ""
    property double shown: 0
    property var shares: []
    onOpenChanged: if (!open) front = ""
    function show() { front = "details"; open = true }
    function share(name, value) { shares = shares.concat([[name, value]]); this[name] = value }
}
