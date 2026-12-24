pragma Singleton
import QtQuick
QtObject {
    property int count: 1
    property int resyncs: 0
    function resyncEverything() { resyncs++ }
}
