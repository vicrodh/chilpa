import QtQuick

// A place for a surface that opens over the window: a dialog, a sheet, a
// menu. Nothing of it exists until `need` asks for it the first time, so a
// window that never opens it does not carry it. Once built it stays, with
// what it holds.
Loader {
    id: place
    active: false
    readonly property bool opened: item !== null && item.opened === true
    function need() {
        active = true
        return item
    }
}
