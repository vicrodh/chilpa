import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Components"

// Master-detail browse view for Labels, Artists and Composers: a left A-Z rail
// with quick letter jump, paired with the selected entity's albums on the right.
Item {
    id: browser
    property string entityKind: "label"
    property int total: 0
    property int revision: 0
    // Pairs of [row, letter]: where each letter starts among the rows.
    property var letters: []
    property var entryAt: null
    // The name of any row, given by a list that holds them all. Without it
    // the rows arrive by pages, and one that says nothing has not been read.
    property var nameAt: null
    property var seekRange: null
    property var excludedSources: []
    property string artistRole: "album"
    property Item scrollbarOverlay: null
    // What a floating player covers of the rows: 0 where the view already
    // ends above it.
    property real playerClearance: Metrics.floatingPlayerClearance
    property bool ready: true
    // What the rows answer (the search, the order, the sources). Rows that
    // arrive for the same question never move the selection.
    property string query: ""
    // Where the visit keeps the selection and the place in the list; empty keeps nothing.
    property string memory: ""
    property string selectedName: ""
    property var selectedRaw: null
    property int selectedRow: -1
    signal openFullPage(var raw)

    // The question the selection was last settled for.
    property string answered: ""
    // The first row in view, and the one Back returns to until the rows are there.
    property int firstRow: 0
    property int awaitedRow: -1

    readonly property string error: detail.error
    readonly property var headingByIndex: {
        const map = ({})
        for (const pair of letters || []) map[pair[0]] = pair[1]
        return map
    }

    function readEntry(index) {
        if (!entryAt || index < 0 || index >= total) return ({})
        return entryAt(index, revision) || ({})
    }
    function selectRow(index) {
        const item = readEntry(index)
        if (!item.name) return
        selectedName = item.name
        selectedRaw = item.raw || item
        selectedRow = index
        answered = query
        remember()
    }
    function ensureSelection() {
        if (!ready) return
        if (total <= 0) { selectedName = ""; selectedRaw = null; selectedRow = -1; answered = query; return }
        const asked = answered !== "" && answered !== query
        if (selectedName !== "") {
            const probe = nameAt ? total : Math.min(total, Metrics.discoveryPageSize)
            let unread = total > probe
            for (let i = -1; i < probe; ++i) {
                const row = i < 0 ? selectedRow : i
                const name = nameAt && row >= 0 && row < total ? nameAt(row, revision) : readEntry(row).name
                if (name === selectedName) { selectRow(row); return }
                if (i >= 0 && !name) unread = true
            }
            // Below what is read it may still be there; with every row read, it is gone.
            if (!asked && unread) { answered = query; return }
        }
        if (!readEntry(0).name) return
        selectRow(0)
        if (asked) railList.positionViewAtBeginning()
    }
    function remember() {
        if (memory !== "") Visit.place(memory + "\u001fsidebar", { name: selectedName, raw: selectedRaw, at: selectedRow, row: awaitedRow >= 0 ? awaitedRow : firstRow })
    }
    function restorePlace() {
        if (awaitedRow < 0 || !visible || !ready || total <= 0 || railList.height <= 0) return
        railList.positionViewAtIndex(Math.min(awaitedRow, total - 1), ListView.Beginning)
        awaitedRow = -1
    }
    function requestVisible() {
        if (!visible || total <= 0 || railList.height <= 0) return
        // Rows with a heading are taller: the list says which are in view.
        const first = railList.indexAt(0, railList.contentY)
        if (first < 0) return
        const end = railList.indexAt(0, railList.contentY + railList.height - 1)
        const last = end >= 0 ? end : first + Math.ceil(railList.height / Metrics.scenePanelRow)
        if (awaitedRow < 0 && firstRow !== first) { firstRow = first; remember() }
        if (seekRange) seekRange(Math.max(0, first - Metrics.gap4), Math.min(total - 1, last + Metrics.gap4))
    }
    function jumpTo(row) {
        if (row < 0 || row >= total) return
        railList.positionViewAtIndex(row, ListView.Beginning)
        Qt.callLater(requestVisible)
    }
    function settle() {
        railList.forceLayout()
        restorePlace()
        ensureSelection()
        requestVisible()
    }
    function retry() { detail.retry() }

    onTotalChanged: Qt.callLater(settle)
    onRevisionChanged: Qt.callLater(settle)
    onReadyChanged: Qt.callLater(settle)
    onVisibleChanged: if (visible) Qt.callLater(settle)
    Component.onCompleted: {
        const place = memory !== "" ? Visit.recall(memory + "\u001fsidebar", null) : null
        if (place && place.name) {
            selectedName = place.name; selectedRaw = place.raw; selectedRow = place.at
            awaitedRow = place.row > 0 ? place.row : -1
        }
        Qt.callLater(settle)
    }

    Item {
        id: railPane
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Metrics.scenePanelRailWidth + (strip.visible ? strip.width + Metrics.gap4 : 0)

        KeptOffset { id: kept; view: railList; rows: browser.total }
        ListView {
            id: railList
            objectName: "entitySidebarList"
            anchors.left: parent.left
            anchors.right: strip.visible ? strip.left : parent.right
            anchors.rightMargin: strip.visible ? Metrics.gap4 : 0
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            // Through the keeper, so it has the new count before the list starts over.
            model: kept.rows
            clip: true
            reuseItems: true
            cacheBuffer: Metrics.scenePanelRow * Metrics.gap6
            bottomMargin: Metrics.contentBottom
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar { bottomClearance: browser.playerClearance }
            onContentYChanged: browser.requestVisible()
            onHeightChanged: Qt.callLater(browser.settle)

            // One stop for Tab: the arrows walk the rows, Enter shows one.
            activeFocusOnTab: true
            highlightFollowsCurrentItem: false
            // Its own arrows answer with Ctrl held too.
            keyNavigationEnabled: false
            Accessible.role: Accessible.List
            Accessible.name: browser.entityKind === "label" ? I18n.tr("Labels", I18n.rev)
                : browser.entityKind === "artist" ? I18n.tr("Artists", I18n.rev) : I18n.tr("Composers", I18n.rev)
            function walk(row) {
                if (count === 0) return
                currentIndex = Math.max(0, Math.min(count - 1, row))
                positionViewAtIndex(currentIndex, ListView.Contain)
            }
            // A new count puts the current row back on the first one.
            onModelChanged: currentIndex = Math.min(count - 1, Math.max(0, browser.selectedRow))
            onActiveFocusChanged: if (activeFocus) walk(browser.selectedRow)
            Keys.onPressed: event => {
                // Those are the window's shortcuts: Ctrl with an arrow is the volume.
                if (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier)) return
                const page = Math.max(1, Math.floor(height / Metrics.scenePanelRow) - 1)
                switch (event.key) {
                case Qt.Key_Return: case Qt.Key_Enter: case Qt.Key_Space: browser.selectRow(currentIndex); break
                case Qt.Key_Up: walk(currentIndex - 1); break
                case Qt.Key_Down: walk(currentIndex + 1); break
                case Qt.Key_Home: walk(0); break
                case Qt.Key_End: walk(count - 1); break
                case Qt.Key_PageUp: walk(currentIndex - page); break
                case Qt.Key_PageDown: walk(currentIndex + page); break
                default: return
                }
                event.accepted = true
            }

            delegate: EntitySidebarRow {
                id: itemRow
                required property int index
                readonly property var itemData: browser.readEntry(index)
                objectName: "entitySidebarRow:" + (itemData.name || "")
                width: railList.width - Metrics.gap8
                heading: browser.headingByIndex[index] || ""
                name: itemData.name || ""
                detail: itemData.detail || ""
                kind: browser.entityKind
                portrait: itemData.portrait || ""
                selected: name !== "" && name === browser.selectedName
                focused: railList.activeFocus && ListView.isCurrentItem
                activeImages: browser.visible && itemRow.y + itemRow.height > railList.contentY && itemRow.y < railList.contentY + railList.height
                onActivated: { railList.currentIndex = index; browser.selectRow(index) }
            }
        }

        AlphaStrip {
            id: strip
            objectName: "entityAlphaRail"
            visible: letters.length > 0
            letters: (browser.letters || []).map(pair => [pair[1], pair[0]])
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Metrics.contentBottom
            onJumped: row => browser.jumpTo(row)
        }
    }

    Rectangle {
        id: divider
        anchors.left: railPane.right
        anchors.leftMargin: Metrics.gap8
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Metrics.hairline
        color: Theme.color.strokeHairline
    }

    EntityDetail {
        id: detail
        anchors.left: divider.right
        anchors.leftMargin: Metrics.gap16
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        kind: browser.entityKind
        name: browser.selectedName
        excludedSources: browser.excludedSources
        artistRole: browser.artistRole
        memory: browser.memory
        scrollbarOverlay: browser.scrollbarOverlay
        onOpenRequested: if (browser.selectedRaw) browser.openFullPage(browser.selectedRaw)
    }
}
