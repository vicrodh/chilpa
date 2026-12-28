import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The collections, above the smart playlists, for whoever asked for them in
// Settings. The block is their own crate's: its file is read only then, and
// nothing is read for it while this is out of sight.
Loader {
    id: mixtapes
    objectName: "sidebarMixtapes"
    property string query: ""
    property real room: 0
    property real spare: 0
    readonly property bool showing: !!item && item.shown.length > 0
    // There are some, whatever the filter leaves of them.
    readonly property bool holds: !!item && item.listed.length > 0
    readonly property real taken: showing ? height + Metrics.gap6 : 0 // derived: the block and its gap
    signal listOpened()

    width: parent ? parent.width : 0
    active: Prefs.collectionsInSidebar && visible
    source: "qrc:/qt/qml/app/chilpa/mixtapes/qml/Components/MixtapeBlock.qml"
    Binding { target: mixtapes.item; property: "query"; value: mixtapes.query }
    Binding { target: mixtapes.item; property: "room"; value: mixtapes.room }
    Binding { target: mixtapes.item; property: "spare"; value: mixtapes.spare }
    Connections { target: mixtapes.item; function onListOpened() { mixtapes.listOpened() } }
}
