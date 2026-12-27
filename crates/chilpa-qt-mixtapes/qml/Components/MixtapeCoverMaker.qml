import QtQuick

// Where the cover maker meets collections. This Chilpa has none: `here` says
// so, and no menu offers it.
QtObject {
    readonly property bool here: false
    // It moves when a cover was made or changed there.
    readonly property int rev: 0
    // Whether the cover it has was made there, and can be gone back to.
    function editable(mixtapeId) { return false }
    function request(mixtapeId) {}
}
