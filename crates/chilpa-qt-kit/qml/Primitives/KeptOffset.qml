import QtQuick

// A list whose model is a row count starts over at its first row each time
// the count changes: a collection that loads page by page went back to the
// top on every page. This puts the list back where it was, within the rows
// there are now; emptied, it shows its start, where its header says why.
QtObject {
    id: keeper
    required property ListView view
    // The count that is the list's model, or -1 while its model is not one.
    // Given, not read from the list: reading a list's model while it swaps
    // one crashes Qt.
    property int rows: -1
    // Off where the list does not scroll by itself, inside an outer one.
    property bool active: true
    property real offset: 0
    property int seen: -1
    readonly property Connections watch: Connections {
        target: keeper.view
        function onContentYChanged() {
            if (keeper.rows >= 0 && keeper.rows === keeper.seen)
                keeper.offset = keeper.view.contentY - keeper.view.originY
        }
        function onModelChanged() {
            const rows = keeper.rows, view = keeper.view
            if (rows >= 0 && keeper.seen >= 0 && keeper.active) {
                view.forceLayout()
                const start = view.originY - view.topMargin
                const end = Math.max(start, view.originY + view.contentHeight + view.bottomMargin - view.height)
                view.contentY = Math.min(Math.max(view.originY + keeper.offset, start), end)
                keeper.offset = view.contentY - view.originY
            }
            keeper.seen = rows
        }
    }
}
