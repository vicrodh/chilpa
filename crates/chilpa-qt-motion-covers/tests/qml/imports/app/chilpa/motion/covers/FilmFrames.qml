import QtQuick

// The bridge as the tests see it: what it was asked for, in order.
QtObject {
    property var asked: []
    property bool busy: false
    signal arrived(int memory, var shape, bool modern, bool full)
    signal ended()
    function open(album, card) { asked = asked.concat([["open", album, card]]); return !busy }
    function close() { asked = asked.concat([["close"]]) }
    function hold(held) { asked = asked.concat([["hold", held]]) }
    function taken() { asked = asked.concat([["taken"]]) }
}
