import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The saved selections of one kind: cards with a check over the cover, or
// rows with a check. A card's cover or a row opens its tracks; the check
// marks it for the next review. Nothing reaches the player before a sync.
// Cards and rows are one Tab stop: the arrows move, Enter opens, Space checks.
Item {
    id: panel
    property var rows: []
    property bool grid: true
    property bool busy: false
    // The list's name for assistive tech.
    property string label
    // What a task that reads the selections says while it runs; the list is empty until it ends.
    property string waiting
    // The kind, page and search shown: another one starts at the top, on its first entry once
    // the model holds the new rows (moved there earlier, the current entry would follow an old row).
    property string place
    property bool restarting: false
    onPlaceChanged: restarting = true
    // Room over the first row, for what scrolls with the list.
    property real topMargin: 0
    signal toggled(string id)
    signal opened(string id)
    function takeFocus() { if (view.item) view.item.forceActiveFocus() }
    // The very top, margin included: the views' own positionViewAtBeginning stops under the margin.
    function toTop() {
        if (!view.item) return
        view.item.cancelFlick()
        view.item.contentY = view.item.originY - view.item.topMargin
    }
    // The cards or the rows on screen.
    readonly property Item list: view.item
    // Cards share the track left of the scrollbar's gutter; what always stays in sight is one card row
    // in the grid and two rows in the list.
    readonly property real track: Math.max(0, width - Metrics.gap16) // derived: the scrollbar's gutter
    readonly property int columns: Math.max(1, Math.floor((track + Metrics.gridGap) / (DeviceLayout.tileWidth + Metrics.gridGap))) // derived: as many tiles and gaps as the track holds
    readonly property real cellWidth: Math.max(1, Math.floor(track / columns)) // derived: the track shared by the columns
    readonly property real cellHeight: cellWidth - Metrics.gridGap + DeviceLayout.tileText + Metrics.gap22 // derived: a square cover, its text and the gap under it
    readonly property real floor: grid ? cellHeight : DeviceLayout.rowHeight * 2 // derived: one card row or two rows
    readonly property var entries: Array.isArray(rows) ? rows : []
    readonly property string checkName: I18n.tr("Sync to the player", I18n.rev)
    // Home and End go to the ends; the arrows are the view's own. A list that takes the keyboard
    // brings its current entry into view; a press on another row leaves the list where it is.
    function jump(list, event) {
        if (event.key === Qt.Key_Home) list.currentIndex = 0
        else if (event.key === Qt.Key_End) list.currentIndex = list.count - 1
        else return
        event.accepted = true
    }

    KeyedModel { id: selections; keyField: "id"; items: panel.entries }
    Connections {
        target: selections.pending
        function onTriggered() {
            if (!panel.restarting || !view.item) return
            panel.restarting = false
            panel.toTop()
            view.item.currentIndex = view.item.count > 0 ? 0 : -1
        }
    }
    Loader { id: view; anchors.fill: parent; sourceComponent: panel.grid ? cards : lines }
    Component {
        id: cards
        GridView {
            id: cardGrid
            objectName: "deviceSelections"
            Accessible.role: Accessible.List
            Accessible.name: panel.label
            activeFocusOnTab: count > 0
            keyNavigationEnabled: true
            Keys.onPressed: (event) => panel.jump(cardGrid, event)
            onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, GridView.Contain)
            onActiveFocusChanged: if (activeFocus && currentItem && currentItem.activeFocus) positionViewAtIndex(currentIndex, GridView.Contain)
            readonly property int columns: panel.columns
            cellWidth: panel.cellWidth
            cellHeight: panel.cellHeight
            topMargin: panel.topMargin
            // A new margin over the first row keeps a list at its very top there; a scrolled one keeps its rows.
            property bool atTop: true
            onContentYChanged: atTop = contentY - originY + topMargin < 0.5
            onTopMarginChanged: if (atTop) contentY = originY - topMargin
            model: selections
            clip: true
            reuseItems: true
            cacheBuffer: cellHeight * 2 // derived: two rows of runway
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
            delegate: AlbumTile {
                required property var entry
                required property int index
                width: Math.max(0, cardGrid.cellWidth - Metrics.gridGap)
                title: entry.name || ""
                detail: entry.description || ""
                art: entry.art || ""
                glyph: DeviceLayout.glyph(entry.kind)
                // The check syncs the selection to the player: every saved selection may be
                // chosen, so the removal gate stays open and only an entry without an id is held.
                checkable: !!entry.id
                stageable: true
                checkName: panel.checkName
                checked: entry.checked === true
                openable: !!entry.id
                busy: panel.busy
                activeFocusOnTab: false
                onOpened: { cardGrid.currentIndex = index; panel.opened(entry.id) }
                onToggled: { cardGrid.currentIndex = index; panel.toggled(entry.id) }
            }
        }
    }
    Component {
        id: lines
        ListView {
            id: lineList
            objectName: "deviceSelections"
            Accessible.role: Accessible.List
            Accessible.name: panel.label
            activeFocusOnTab: count > 0
            keyNavigationEnabled: true
            Keys.onPressed: (event) => panel.jump(lineList, event)
            onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
            onActiveFocusChanged: if (activeFocus && currentItem && currentItem.activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
            topMargin: panel.topMargin
            // A new margin over the first row keeps a list at its very top there; a scrolled one keeps its rows.
            property bool atTop: true
            onContentYChanged: atTop = contentY - originY + topMargin < 0.5
            onTopMarginChanged: if (atTop) contentY = originY - topMargin
            model: selections
            clip: true
            reuseItems: true
            cacheBuffer: DeviceLayout.rowHeight * 2 // derived: two rows on each side
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
            delegate: DeviceMusicRow {
                required property var model
                required property int index
                readonly property var sourceEntry: model?.entry || ({})
                width: Math.max(0, lineList.width - Metrics.gap16) // derived: the scrollbar's gutter
                rowIndex: index
                entry: ({ id: sourceEntry.id || "", title: sourceEntry.name || "", detail: sourceEntry.description || "", checked: sourceEntry.checked === true, open: !!sourceEntry.id })
                checkable: true
                checkName: panel.checkName
                busy: panel.busy
                onToggled: id => { lineList.currentIndex = index; panel.toggled(id) }
                onOpened: id => { lineList.currentIndex = index; panel.opened(id) }
            }
        }
    }
    Text {
        objectName: "deviceSelectionEmpty"
        x: Metrics.gap16
        y: panel.topMargin + Math.max(0, panel.height - panel.topMargin - height) / 2 // derived: centred under the margin
        width: Math.max(0, parent.width - Metrics.gap16 * 2) // derived: symmetric empty-status padding
        visible: panel.entries.length === 0
        text: panel.waiting !== "" ? panel.waiting : I18n.tr("No matching selections. Create a local playlist or save a query in Refine.", I18n.rev)
        textFormat: Text.PlainText
        wrapMode: Text.WordWrap
        horizontalAlignment: Text.AlignHCenter
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
    CutTextTips { watching: panel }
}
