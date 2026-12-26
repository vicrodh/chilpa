import QtQuick
import QtQuick.Window

// The keyboard of a menu: the line it is on, and when Enter or Space takes
// it. With a search the field has the keys and gives them here first. In a
// menu without one no line is marked until a key asks for it, so opened with
// the pointer it looks as it did, and Enter takes nothing unseen.
Item {
    id: keys
    required property var menu
    required property ListView list
    // Its actions under the lines, when it has them.
    property MenuFooter footer: null
    // The search field has the keyboard: what writes in it is its own.
    property bool typing: false
    readonly property var lines: menu.shown
    // The line the keys were put on, by what it is: read again under an open
    // menu the lines move, go and come back, and its place would be another
    // choice.
    property var on: null
    // Where that line is; -1 for nowhere. A search starts on its first result.
    readonly property int at: on ? find(on) : menu.searchable ? next(-1, 1) : -1

    // What the choice does goes before what it says: two devices can have
    // one name, and one device a line to connect it and a line to forget it.
    function nameOf(entry) {
        const own = [entry.act, entry.protocol, entry.id, entry.source, entry.value]
        return JSON.stringify(own.some((part) => part !== undefined) ? own : entry.text)
    }
    function find(line) {
        let before = 0
        return lines.findIndex((row) => nameOf(row.entry) === line.name && before++ === line.before)
    }
    function next(from, step) {
        for (let index = from + step; index >= 0 && index < lines.length; index += step) {
            const entry = lines[index].entry
            if (!entry.separator && !entry.note && entry.enabled !== false)
                return index
        }
        return -1
    }
    function start() {
        forget()
        up = 0
        on = pointed = rested = null
        focus = true
        if (menu.searchable)
            mark(checked() >= 0 ? checked() : at)
    }
    function checked() { return lines.findIndex((row) => row.entry.checked) }
    function mark(index) {
        if (index < 0)
            return
        const name = nameOf(lines[index].entry)
        on = { name: name, before: lines.slice(0, index).filter((row) => nameOf(row.entry) === name).length }
    }
    function land(index) {
        if (index < 0)
            return
        mark(index)
        list.currentIndex = index
        list.positionViewAtIndex(index, ListView.Contain)
    }
    // With a search the pointer marks as well, where it goes: a line that
    // comes to be under it because the lines were read again is not marked.
    // `pointed` is where it was last, `rested` where it was at the reading.
    property var pointed: null
    property var rested: null
    function point(index, where) {
        const still = rested !== null && where.x === rested.x && where.y === rested.y
        rested = null
        if (!still)
            mark(index)
    }
    // The first step goes from the checked line; at either end it stays.
    function step(by) {
        const from = at >= 0 ? at : checked()
        const to = from < 0 && by < 0 ? next(lines.length, by) : next(from, by)
        land(to >= 0 ? to : next(from - by, by))
    }
    // Lines read again under an open menu put the list back at its start.
    onLinesChanged: {
        rested = pointed
        if (menu.visible)
            stay.restart()
    }
    Timer { id: stay; interval: 0; onTriggered: keys.land(keys.at) }

    // Enter or Space takes the line when it is let go, if it was pressed
    // here. Taken at the press, the menu would be gone with the key still
    // down, and what it repeats would go to whoever has the keyboard then: a
    // list, or the window's play and pause.
    function take() {
        if (footer && footer.take())
            return
        // A menu that leaves the keyboard with its opener is marked by it.
        const index = menu.focus ? at : lines.findIndex((row) => row.entry.focused)
        const line = list.itemAtIndex(index)
        menu.choose(index, line ? menu.y + line.mapToItem(menu.contentItem, 0, 0).y : 0)
    }
    // The key held to take the line, and what had the keyboard at its press:
    // Tab moves that on without being heard here. The last one let go, and when.
    property int down: 0
    property real downAt: 0
    property Item held: null
    property int up: 0
    property real upAt: 0
    readonly property bool live: Window.active
    onLiveChanged: forget()
    function forget() {
        down = 0
        held = null
        settle.stop()
    }
    // X11 repeats a held key as a release and a press, and Qt says they are
    // repeats only if it had read both. A press this soon after the release
    // of the same key is one too: no finger is that fast. So a key let go
    // waits to be let go for good, but not after a tap: repeating starts later
    // than that, and a timer here goes by frames, which can be slow.
    readonly property int tap: 100
    Timer { id: settle; interval: 30; onTriggered: keys.release() }
    function release() {
        const same = Window.activeFocusItem === held
        forget()
        if (same)
            take()
    }
    function repeated(event) { return event.isAutoRepeat || event.key === up && Date.now() - upAt < settle.interval }
    function takes(event) { return event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space }

    function released(event) {
        if (event.isAutoRepeat || !takes(event))
            return
        up = event.key
        upAt = Date.now()
        if (down === up)
            upAt - downAt < tap ? release() : settle.restart()
    }
    function pressed(event) {
        if (takes(event) && repeated(event)) {
            settle.stop()
        } else if (event.key === Qt.Key_Escape || typing && event.key === Qt.Key_Space) {
            return
        } else if (down === 0) {
            up = 0
            if (takes(event)) {
                down = event.key
                downAt = Date.now()
                held = Window.activeFocusItem
            } else if (!moved(event))
                return
        }
        event.accepted = true
    }
    function moved(event) {
        if (!activeFocus && !typing)
            return false
        switch (event.key) {
        case Qt.Key_Up: step(-1); return true
        case Qt.Key_Down: step(1); return true
        case Qt.Key_Home: if (!typing) land(next(-1, 1)); return !typing
        case Qt.Key_End: if (!typing) land(next(lines.length, -1)); return !typing
        }
        return false
    }

    // Tab goes between the lines and the footer.
    activeFocusOnTab: !menu.searchable
}
