import QtQuick

// The reader as the tests see it: `records` holds the documents by id.
QtObject {
    property double looked: 0
    property double playing: 0
    property int contentRev: 0
    property int remoteRev: 0
    readonly property string document: JSON.stringify(DetailsRecords.of(looked) || DetailsRecords.of(playing) || {})
    signal visited(string url)
    function visit(site) { DetailsRecords.sites = DetailsRecords.sites.concat([site]) }
    Component.onCompleted: DetailsRecords.readers += 1
    Component.onDestruction: DetailsRecords.readers -= 1
}
