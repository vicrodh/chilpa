import QtQuick

// The bridge as the tests see it: what it was asked for, in order.
QtObject {
    objectName: "movingFrames"
    property var asked: []
    property bool busy: false
    signal arrived(var frame)
    function open(album, side) { asked = asked.concat([["open", album, side]]); return !busy }
    function close() { asked = asked.concat([["close"]]) }
    function hold(held) { asked = asked.concat([["hold", held]]) }
    function taken() { asked = asked.concat([["taken"]]) }
}
