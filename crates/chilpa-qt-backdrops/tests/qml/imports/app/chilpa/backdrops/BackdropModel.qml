import QtQuick
// The bridge as the tests see it: they give it its picture.
QtObject {
    property string name: ""
    property string mbid: ""
    property bool own: false
    property bool active: false
    property string source: ""
    onActiveChanged: if (!active) source = ""
    onNameChanged: source = ""
}
