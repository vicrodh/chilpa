pragma Singleton
import QtQuick

QtObject {
    property string lastAsked: ""
    signal asked(string tracks)
    signal queueAsked(string name, int queue)
    property int finished: 0
    function finish() { ++finished }
    property var gave: []
    signal given(string tracks, double playlist)
    function give(tracks, playlist) { gave = [tracks, playlist]; given(tracks, playlist) }
    function show(tracks) { lastAsked = tracks; asked(tracks) }
    function saveQueue(name, queue) { queueAsked(name, queue) }
}
