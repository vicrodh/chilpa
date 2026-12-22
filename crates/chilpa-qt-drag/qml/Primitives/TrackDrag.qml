import QtQuick

// The gesture of dragging tracks out of a list, for whatever takes its
// presses. A list kept in its own order lifts a row in any direction; the
// others only sideways, so an upright drag still scrolls the page they are in.
// What is lifted may land outside the list, on the queue or a playlist;
// failing that, a list kept in its own order moves the row.
QtObject {
    id: drag

    // Where the row is: chosenTrackIdsJson, queueAt and moveInPlaylistTo.
    property var model: null
    property bool reorderable: false
    // The ghost, which is what the drop areas of the window see.
    property Item ghost: null

    property int pressedRow: -1
    property point pressedAt
    // For rows with a press of their own each: where the pointer is in `area`, the list.
    property Item area: null
    property point pointer
    property bool dragging: false
    // The release that ends a drag is a drop, not also a click.
    property bool dropped: false
    property string title
    property string detail
    property int count: 1
    // The ids of the tracks dragged, as JSON, read once when they are lifted.
    property string tracks: "[]"
    // What each playlist does with them, asked once per drag by whoever shows playlists.
    property var verdicts: null
    // A press that may be about to move a row is not the page's to steal.
    readonly property bool holding: pressedRow >= 0 && (reorderable || dragging)

    // The pointer went far enough: whoever has the rows calls `take`.
    signal lifted()

    function press(row, x, y, name, about, several) {
        pressedRow = row
        pressedAt = Qt.point(x, y)
        count = several
        title = name
        detail = about.filter((part) => !!part).join(" · ")
    }
    function move(x, y) {
        if (pressedRow < 0 || dragging) return
        const across = Math.abs(x - pressedAt.x), along = Math.abs(y - pressedAt.y), least = Qt.styleHints.startDragDistance
        if (!(across > least && across > along) && !(reorderable && along > least)) return
        dragging = true
        lifted()
    }
    // What is dragged is that row of the model, or its whole selection.
    function take(row) {
        pressedRow = row
        tracks = model.chosenTrackIdsJson(row)
    }
    // `target` is the row under the pointer, or -1 outside the list.
    function release(target) {
        dropped = dragging
        const from = pressedRow, landed = dragging && ghost !== null && ghost.land()
        reset()
        if (dropped && !landed && reorderable && target >= 0) model.moveInPlaylistTo(from, target)
    }
    // The page took the press, or the list went away under it.
    function reset() {
        pressedRow = -1
        dragging = false
        tracks = "[]"
        verdicts = null
    }
    // The queue takes them at that row of its own; at its end with -1. A list
    // read again meanwhile has other tracks on the row, and nothing is queued.
    function queueAt(to) {
        if (model.chosenTrackIdsJson(pressedRow) === tracks) model.queueAt(pressedRow, to)
    }
}
