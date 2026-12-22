pragma Singleton
import QtQuick
QtObject {
    property string key: "0"
    // What the library would answer the next time it is asked.
    property string next: "0"
    property int asked: 0
    function refresh() { asked += 1; key = next }
}
