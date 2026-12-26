import QtQuick

// The keyboard of a menu without a search: with one, the search field has it
// and does this itself. No line is marked until a key asks for it, so a menu
// opened with the pointer looks as it did, and Enter takes nothing unseen.
Item {
    id: keys
    required property var menu
    required property ListView list
    readonly property var lines: menu.shown
    // The one the keys are on; -1 for none.
    property int at: -1

    function next(from, step) {
        for (let index = from + step; index >= 0 && index < lines.length; index += step) {
            const entry = lines[index].entry
            if (!entry.separator && !entry.note && entry.enabled !== false)
                return index
        }
        return -1
    }
    function start() {
        at = -1
        focus = !menu.searchable
    }
    function land(index) {
        if (index < 0)
            return
        at = index
        list.positionViewAtIndex(index, ListView.Contain)
    }
    // The first step goes from the checked line; at either end it stays.
    function step(by) {
        const from = at >= 0 ? at : lines.findIndex((row) => row.entry.checked)
        const to = from < 0 && by < 0 ? next(lines.length, by) : next(from, by)
        land(to >= 0 ? to : next(from - by, by))
    }
    // Lines read again under an open menu put the list back at its start.
    onLinesChanged: if (at >= 0) Qt.callLater(stay)
    function stay() { land(Math.min(at, lines.length - 1)) }
    function take() {
        const line = at >= 0 ? list.itemAtIndex(at) : null
        if (line)
            menu.choose(at, menu.y + line.mapToItem(menu.contentItem, 0, 0).y)
    }

    // Tab goes between the lines and the footer.
    activeFocusOnTab: !menu.searchable
    Keys.onPressed: (event) => {
        switch (event.key) {
        case Qt.Key_Up: step(-1); break
        case Qt.Key_Down: step(1); break
        case Qt.Key_Home: land(next(-1, 1)); break
        case Qt.Key_End: land(next(lines.length, -1)); break
        case Qt.Key_Return:
        case Qt.Key_Enter:
        case Qt.Key_Space:
            // The key that opened the menu, still held, does not choose.
            if (!event.isAutoRepeat)
                take()
            break
        default: return
        }
        event.accepted = true
    }
}
