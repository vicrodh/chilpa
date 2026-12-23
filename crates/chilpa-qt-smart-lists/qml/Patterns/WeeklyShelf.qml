import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// The Home's lists of the week: made on Monday, the same until the next.
// They are asked for when the Home is met, and nothing runs in between.
Column {
    id: shelf
    objectName: "weeklyShelf"
    property var entry: ({})
    // Draws one list: it reads the `list` it stands for from its parent and
    // calls its `open` and `play`.
    property Component card
    readonly property var lists: JSON.parse(SmartLists.weekly || "[]")
    readonly property bool ready: SmartLists.weekly !== ""
    readonly property bool shown: lists.length > 0
    spacing: Metrics.gap8
    Component.onCompleted: SmartLists.lookWeekly()
    // Hidden with lists in it, the page was left; it also hides while empty.
    property bool away: false
    onVisibleChanged: { if (visible && away) SmartLists.lookWeekly(); away = !visible && shown }
    function openList(id) {
        const window = shelf.Window.window
        const go = () => Navigation.go("smartPlaylist", id)
        if (typeof window?.deferNavigation === "function") window.deferNavigation(go)
        else go()
    }

    SectionHeader { width: parent.width; title: shelf.entry.title || "" }
    Flickable {
        id: rail
        width: parent.width
        height: cards.implicitHeight + Metrics.gap8
        contentWidth: cards.width
        contentHeight: height
        clip: true
        interactive: contentWidth > width
        flickableDirection: Flickable.HorizontalFlick
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.horizontal: ViewportScrollBar {}
        Row {
            id: cards
            spacing: Metrics.gridGap
            Repeater {
                model: shelf.lists
                Loader {
                    required property var modelData
                    readonly property var list: modelData
                    function open() { shelf.openList(list.id) }
                    function play() { SmartLists.useList(list.id, "play") }
                    sourceComponent: shelf.card
                }
            }
        }
    }
}
