import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// The player's music once Chilpa has read it: its views, the origin filter,
// cards or rows 200 at a time, and the files checked for removal, which go to
// Changes and leave the player only after a review is approved.
Item {
    id: view
    property var backend: null
    property var device: ({})
    property bool busy: false
    property bool narrow: false
    property bool grid: true
    // The status error, shown at the removal bar only when staging was refused there.
    property var error: null
    property bool stageFailed: false
    signal layoutAsked(bool grid)
    signal changesAsked()
    readonly property var rows: device.rows || []
    readonly property string place: [device.view, device.origin, device.location, device.page, device.query].join("/")
    // Checks not yet in Changes: a file staged for removal stays checked and is
    // counted there, so the bar here asks only about the rest.
    readonly property real unstaged: Math.max(0, Math.floor(Number(device.unstaged_count) || 0))
    readonly property string noun: {
        const n = Math.max(0, device.total || 0)
        const kind = device.location ? (rows[0] ? rows[0].kind : "") : device.view || "albums"
        if (kind === "albums" || kind === "album") return I18n.trCount("{} album", "{} albums", n, I18n.rev)
        if (kind === "artists" || kind === "artist") return I18n.trCount("{} artist", "{} artists", n, I18n.rev)
        if (kind === "songs" || kind === "song") return I18n.trCount("{} song", "{} songs", n, I18n.rev)
        if (kind === "playlists" || kind === "playlist") return I18n.trCount("{} playlist", "{} playlists", n, I18n.rev)
        return I18n.trCount("{} entry", "{} entries", n, I18n.rev)
    }
    // Cards share the track left of the scrollbar's gutter; a card row is a square cover and its text.
    readonly property real track: Math.max(0, width - Metrics.gap16) // derived: the scrollbar's gutter
    readonly property int columns: Math.max(1, Math.floor((track + Metrics.gridGap) / (DeviceLayout.tileWidth + Metrics.gridGap))) // derived: as many tiles and gaps as the track holds
    readonly property real cellWidth: Math.max(1, Math.floor(track / columns)) // derived: the track shared by the columns
    readonly property real cellHeight: cellWidth - Metrics.gridGap + DeviceLayout.tileText + Metrics.gap22 // derived: a square cover, its text and the gap under it
    // What always stays in sight: one card row in the grid, two rows in the list.
    readonly property real minimumList: grid ? cellHeight : DeviceLayout.rowHeight * 2 // derived: one card row or two rows
    // The height that keeps the bar and the count over the list.
    readonly property real naturalHeight: head.height + Metrics.gap12 + minimumList + Metrics.gap8 + foot.height // derived: the bar and count, the gaps, the list's floor and the foot
    // Folded, the pane's head (the lead), the bar and the count ride the list's top margin: they
    // scroll away with it and come back with it. The pane folds the view when it is short.
    property bool folded: false
    property real lead: 0
    readonly property real over: lead + head.height + Metrics.gap12
    // An empty list cannot scroll (an item view keeps it at its start): the pane's head then stays
    // scrolled away over it and the note shows under the bar.
    readonly property real margin: !folded ? 0 : rows.length === 0 ? over - lead : over
    // How far the list has scrolled from its very top.
    readonly property real scrolled: content.item ? Math.max(0, content.item.contentY - content.item.originY + content.item.topMargin) + (margin < over ? lead : 0) : 0
    // The cards or the rows on screen, whose margin the folded head rides, and what sits under them.
    readonly property Item list: content.item
    readonly property real footRoom: foot.height + Metrics.gap8 // derived: the foot and the gap over it
    // The very top, margin included: the views' own positionViewAtBeginning stops under the margin.
    function toTop() {
        if (!content.item) return
        content.item.cancelFlick()
        content.item.contentY = content.item.originY - content.item.topMargin
    }
    // Another view, filter, place, page or search starts at the top, on its first entry once the
    // model holds the new rows: moved there earlier, the current entry would follow an old row.
    property bool restarting: false
    onPlaceChanged: restarting = true
    onUnstagedChanged: stageFailed = false
    onErrorChanged: if (!error) stageFailed = false
    // The facade publishes before the call returns: a staging that took effect grew the list in
    // Changes. One that did not stays here, and the bar says why.
    function stage() {
        const before = Math.max(0, device.staged_count || 0)
        backend.stageDeviceRemovals()
        stageFailed = Math.max(0, device.staged_count || 0) <= before
        if (!stageFailed) changesAsked()
    }
    // One Tab stop per list: the arrows move the current item, Home and End go to the ends, and
    // the current item takes Enter and Space itself.
    function jump(list, event) {
        if (event.key === Qt.Key_Home) list.currentIndex = 0
        else if (event.key === Qt.Key_End) list.currentIndex = list.count - 1
        else return
        event.accepted = true
    }

    Item {
        id: frame
        width: parent.width
        height: Math.max(0, foot.y - Metrics.gap8)
        clip: view.folded
        // Before the list in the tree, so Tab reaches the bar first; over it on screen while folded.
        Item {
            id: head
            objectName: "devicePlayerHead"
            z: 1
            width: parent.width
            height: count.y + count.height
            y: view.folded ? view.lead - view.scrolled : 0
            DeviceViewBar {
                id: bar
                width: parent.width
                prefix: "devicePlayer"
                tabs: [{ value: "albums", text: I18n.tr("Albums", I18n.rev) }, { value: "artists", text: I18n.tr("Artists", I18n.rev) }, { value: "songs", text: I18n.tr("Songs", I18n.rev) },
                    { value: "playlists", text: I18n.tr("Playlists", I18n.rev) }, { value: "folders", text: I18n.tr("Folders", I18n.rev) }]
                tab: view.device.view || "albums"
                filters: [{ value: "all", text: I18n.tr("All", I18n.rev) }, { value: "this", text: I18n.tr("This Chilpa", I18n.rev) },
                    { value: "other", text: I18n.tr("Other Chilpa", I18n.rev) }, { value: "foreign", text: I18n.tr("Not from Chilpa", I18n.rev) }]
                filter: view.device.origin || "all"
                grid: view.grid
                query: view.device.query || ""
                placeholder: I18n.tr("Search the player…", I18n.rev)
                reloadTip: I18n.tr("Read the player again", I18n.rev)
                narrow: view.narrow
                busy: view.busy
                onTabAsked: value => view.backend.deviceView(value)
                onFilterAsked: value => view.backend.deviceOrigin(value)
                onLayoutAsked: grid => view.layoutAsked(grid)
                onSearchEdited: text => view.backend.deviceSearch(text)
                onReloadAsked: view.backend.readDevice()
            }
            DevicePlayerCount {
                id: count
                y: bar.height + Metrics.gap12
                width: parent.width
                device: view.device
                noun: view.noun
                busy: view.busy
                onBackAsked: view.backend.deviceBack()
            }
            ListRider { id: rider; list: view.list; active: view.folded }
        }
        Loader {
            id: content
            y: view.folded ? 0 : head.height + Metrics.gap12
            width: parent.width
            height: Math.max(0, parent.height - y)
            sourceComponent: view.grid ? cards : lines
        }
    }
    KeyedModel { id: items; keyField: "id"; items: view.rows }
    Connections {
        target: items.pending
        function onTriggered() {
            if (!view.restarting || !content.item) return
            view.restarting = false
            view.toTop()
            content.item.currentIndex = content.item.count > 0 ? 0 : -1
            // Folded, a control of the bar keeps the keyboard in sight.
            rider.keep()
        }
    }
    // Said where the music would be: under the bar, scrolling with the list and its head; in the
    // middle of the list's view when nothing rides its margin.
    Component {
        id: nothing
        Item {
            width: frame.width
            height: view.rows.length === 0 && view.list ? Math.max(note.height + Metrics.gap16 * 2, view.list.height - view.list.topMargin) : 0 // derived: the text and its padding, or the view under the margin
            Text {
                id: note
                objectName: "devicePlayerEmpty"
                anchors.centerIn: parent
                width: Math.max(0, parent.width - Metrics.gap16 * 2) // derived: padding on both sides
                visible: view.rows.length === 0
                text: view.device.query ? I18n.tr("No matching music.", I18n.rev) : I18n.tr("Nothing on the player in this view.", I18n.rev)
                wrapMode: Text.WordWrap
                horizontalAlignment: Text.AlignHCenter
                font.pointSize: Type.body
                color: Theme.color.textSecondary
            }
        }
    }
    Component {
        id: cards
        GridView {
            id: cardGrid
            objectName: "devicePlayerItems"
            Accessible.role: Accessible.List
            Accessible.name: view.noun
            activeFocusOnTab: count > 0
            keyNavigationEnabled: true
            Keys.onPressed: (event) => view.jump(cardGrid, event)
            onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, GridView.Contain)
            onActiveFocusChanged: if (activeFocus && currentItem && currentItem.activeFocus) positionViewAtIndex(currentIndex, GridView.Contain)
            footer: nothing
            readonly property int columns: view.columns
            cellWidth: view.cellWidth
            cellHeight: view.cellHeight
            topMargin: view.margin
            // A new margin over the first row keeps a list at its very top there; a scrolled one keeps its rows.
            property bool atTop: true
            onContentYChanged: atTop = contentY - originY + topMargin < 0.5
            onTopMarginChanged: if (atTop) contentY = originY - topMargin
            model: items
            clip: true
            reuseItems: true
            cacheBuffer: cellHeight * 2 // derived: two rows of runway
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
            delegate: AlbumTile {
                required property var entry
                required property int index
                width: Math.max(0, cardGrid.cellWidth - Metrics.gridGap)
                title: entry.title || ""
                detail: entry.detail || ""
                art: entry.art || ""
                glyph: DeviceLayout.glyph(entry.kind)
                cover: entry.cover || ""
                tag: entry.origin_tag || ""
                checkable: true
                // Files this computer synced leave from Sync, never from here.
                stageable: entry.stageable === true && entry.origin !== "this"
                checked: entry.checked === true
                openable: entry.open === true
                busy: view.busy
                activeFocusOnTab: false
                onOpened: { cardGrid.currentIndex = index; view.backend.deviceOpen(entry.id) }
                onToggled: { cardGrid.currentIndex = index; view.backend.deviceToggle(entry.id) }
            }
        }
    }
    Component {
        id: lines
        ListView {
            id: lineList
            objectName: "devicePlayerItems"
            Accessible.role: Accessible.List
            Accessible.name: view.noun
            activeFocusOnTab: count > 0
            keyNavigationEnabled: true
            Keys.onPressed: (event) => view.jump(lineList, event)
            onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
            onActiveFocusChanged: if (activeFocus && currentItem && currentItem.activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
            footer: nothing
            topMargin: view.margin
            // A new margin over the first row keeps a list at its very top there; a scrolled one keeps its rows.
            property bool atTop: true
            onContentYChanged: atTop = contentY - originY + topMargin < 0.5
            onTopMarginChanged: if (atTop) contentY = originY - topMargin
            model: items
            clip: true
            reuseItems: true
            cacheBuffer: DeviceLayout.lineHeight * 4 // derived: four rows of runway
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
            delegate: DeviceItemRow {
                required property var model
                required property int index
                width: Math.max(0, lineList.width - Metrics.gap16) // derived: the scrollbar's gutter
                entry: model.entry
                rowIndex: index
                busy: view.busy
                narrow: view.narrow
                activeFocusOnTab: false
                onOpened: id => { lineList.currentIndex = index; view.backend.deviceOpen(id) }
                onToggled: id => { lineList.currentIndex = index; view.backend.deviceToggle(id) }
            }
        }
    }
    DevicePlayerFoot {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        device: view.device
        busy: view.busy
        unstaged: view.unstaged
        error: view.error
        stageFailed: view.stageFailed
        narrow: view.narrow
        onPageAsked: page => view.backend.devicePage(page)
        onStageAsked: view.stage()
        onClearAsked: view.backend.clearDeviceChecks()
    }
    CutTextTips { watching: view }
}
