import QtQuick
QtObject {
    property string genreLinks: "{}"
    property bool preview: false
    // What a test says of whether the record is there; unsaid, nothing.
    property var found
    property int albumId: 0
    property int remoteRev: 0
    property int contentRev: 0
    property int tracksRev: 0
    property int selectedId: 0
    property bool explicitContent: false
    property bool aiGenerated: false
    property string title: ""
    property string art: ""
    property string artist: ""
    property string artistInformation: "{}"
    property string kindLine: ""
    property string summary: ""
    property string quality: ""
    property string label: ""
    property int tier: 0
    property string discs: ""
    property string info: ""
    property bool found: false
    property string versions: "[]"
}
