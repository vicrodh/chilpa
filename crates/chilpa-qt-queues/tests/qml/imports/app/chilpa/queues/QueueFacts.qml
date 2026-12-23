pragma Singleton
import QtQuick
QtObject {
    property int revision: 0
    property var known: ({})
    property var asked: []
    property int forgotten: 0
    function show(queue, rev) { asked = asked.concat([queue]) }
    function forget() { ++forgotten }
    function of(id, name, rev) { return (known[id] || {})[name] || "" }
}
