import QtQuick
import app.chilpa
import app.chilpa.smart.lists

// The lists that are their rules, above the ones made by hand. The block is
// their own crate's and is read from its file only once there is one, so a
// listener without them pays for none.
Loader {
    id: smart
    objectName: "sidebarSmartLists"
    property string query: ""
    property real room: 0
    readonly property bool showing: !!item && item.shown.length > 0
    signal listOpened()

    // Read again with the library too: while it is upgraded there is none.
    active: SmartLists.catalog(SmartLists.rev + Library.rev) !== "[]"
    source: "qrc:/qt/qml/app/chilpa/smart/lists/qml/Components/SmartListBlock.qml"
    Binding { target: smart.item; property: "query"; value: smart.query }
    Binding { target: smart.item; property: "room"; value: smart.room }
    Connections { target: smart.item; function onListOpened() { smart.listOpened() } }
}
