pragma Singleton
import QtQuick

QtObject {
    property string lastAsked: ""
    signal asked(string tracks)
    signal queueAsked(string name, int queue)
    function finish() {}
    function show(tracks) { lastAsked = tracks; asked(tracks) }
    function saveQueue(name, queue) { queueAsked(name, queue) }
}
