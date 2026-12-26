pragma Singleton
import QtQuick

QtObject {
    property var records: ({})
    property var sites: []
    // How many readers there are now.
    property int readers: 0
    function of(id) { return records[id] }
}
