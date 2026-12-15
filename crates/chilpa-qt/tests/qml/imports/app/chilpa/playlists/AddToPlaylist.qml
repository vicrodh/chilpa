pragma Singleton
import QtQuick
QtObject {
    property string trackIds: "[]"
    property string queueName: ""
    signal queueAsked(string name)
    function finish() {}
    function show(ids) { trackIds = ids }
    function saveQueue(name) { queueName = name; queueAsked(name) }
}
