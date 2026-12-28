import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// The items of a collection as rows, and in the expandable view the tracks of
// those opened under them. Only what is near the window is made.
Item {
    id: pane
    property alias rows: list.model
    property string label
    property real headHeight: 0
    property MixtapeColumns columns: null
    property bool expandable: false
    property bool movable: false
    property bool selecting: false
    property var picked: ({})
    readonly property alias view: list
    signal opened(var entry, int index, int modifiers)
    signal played(var entry)
    signal menuAsked(var entry, Item row, real x, real y)
    signal moved(var entry, int to)

    // By id, those whose tracks are shown.
    property var unfolded: ({})
    function fold(entry) { unfolded = Object.assign({}, unfolded, { [entry.id]: !unfolded[entry.id] }); delete heights[entry.id] }
    // By id, how high the tracks of each were: one that was far away is made
    // again, and its tracks come after it.
    readonly property var heights: ({})
    function foldable(entry) { return expandable && (entry.kind === "album" || entry.kind === "playlist") }

    ListView {
        id: list
        objectName: "mixtapeRows"
        anchors.fill: parent
        leftMargin: Metrics.contentX
        rightMargin: Metrics.contentX
        bottomMargin: Metrics.contentBottom
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        // An opened one keeps its tracks while it is in sight.
        reuseItems: !pane.expandable
        ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8; bottomClearance: Metrics.floatingPlayerClearance }
        header: Item { height: pane.headHeight; width: 1 }

        Accessible.role: Accessible.List
        Accessible.name: pane.label
        activeFocusOnTab: count > 0
        keyNavigationEnabled: true
        onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
        onActiveFocusChanged: if (activeFocus && currentItem && currentItem.activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
        Keys.onPressed: event => {
            const row = currentItem, step = event.key === Qt.Key_Up ? -1 : event.key === Qt.Key_Down ? 1 : 0
            if (event.key === Qt.Key_Home) currentIndex = 0
            else if (event.key === Qt.Key_End) currentIndex = count - 1
            // Among the tracks of one, the keys are theirs.
            else if (!row || !row.onRow) return
            else if (step !== 0 && event.modifiers & Qt.AltModifier) {
                const to = currentIndex + step
                if (pane.movable && to >= 0 && to < count) pane.moved(row.entry, to)
            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || pane.selecting && event.key === Qt.Key_Space) { if (!event.isAutoRepeat) pane.opened(row.entry, currentIndex, event.modifiers) }
            else if ((event.key === Qt.Key_Right || event.key === Qt.Key_Left) && pane.foldable(row.entry)) { if ((pane.unfolded[row.entry.id] === true) !== (event.key === Qt.Key_Right)) pane.fold(row.entry) }
            else if (event.key === Qt.Key_Menu) pane.menuAsked(row.entry, row, row.width / 2, Metrics.rowPlaylist / 2) // derived: from its middle
            else return
            event.accepted = true
        }

        delegate: FocusScope {
            id: slot
            required property var entry
            required property int index
            readonly property alias onRow: line.activeFocus
            readonly property bool open: pane.foldable(entry) && pane.unfolded[entry.id] === true
            width: ListView.view.width - Metrics.contentHorizontalMargins
            height: line.height + (tracks.item ? tracks.item.implicitHeight : 0)
            // Whether a press there is the row's, and not of a control in it.
            function takes(x, y) { return y < line.height && !line.controlAt(x, y) }

            MixtapeRow {
                id: line
                focus: true
                width: parent.width
                height: implicitHeight
                entry: slot.entry
                number: slot.index + 1
                columns: pane.columns
                selecting: pane.selecting
                selected: pane.selecting && pane.picked[slot.entry.id] === true
                foldable: pane.foldable(slot.entry)
                unfolded: slot.open
                onOpened: pane.opened(slot.entry, slot.index, Qt.NoModifier)
                onPlayed: pane.played(slot.entry)
                onFolded: pane.fold(slot.entry)
                onMenuAsked: (x, y) => pane.menuAsked(slot.entry, line, x, y)
            }
            Loader {
                id: tracks
                y: line.height
                width: parent.width
                active: slot.open
                sourceComponent: MixtapeExpanded { width: slot.width; entry: slot.entry; viewport: list; before: pane.heights[slot.entry.id] || 0; onLaid: height => pane.heights[slot.entry.id] = height }
            }
        }
    }
    MixtapeRowsDrag {
        anchors.fill: list
        rows: list
        movable: pane.movable && !pane.selecting
        repeats: pane.selecting
        onChosen: (entry, index, modifiers) => { list.currentIndex = index; pane.opened(entry, index, modifiers) }
        onDropped: (entry, to) => pane.moved(entry, to)
    }
}
