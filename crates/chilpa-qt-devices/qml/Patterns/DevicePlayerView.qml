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
    readonly property int unstaged: Math.max(0, device.unstaged_count || 0)
    readonly property string noun: {
        const n = Math.max(0, device.total || 0)
        const kind = device.location ? (rows[0] ? rows[0].kind : "") : device.view || "albums"
        if (kind === "albums" || kind === "album") return I18n.trCount("{} album", "{} albums", n, I18n.rev)
        if (kind === "artists" || kind === "artist") return I18n.trCount("{} artist", "{} artists", n, I18n.rev)
        if (kind === "songs" || kind === "song") return I18n.trCount("{} song", "{} songs", n, I18n.rev)
        if (kind === "playlists" || kind === "playlist") return I18n.trCount("{} playlist", "{} playlists", n, I18n.rev)
        return I18n.trCount("{} entry", "{} entries", n, I18n.rev)
    }
    // Two rows stay in sight whatever the bar, the count and the foot take; the pane's head scrolls first.
    readonly property real minimumList: DeviceLayout.lineHeight * 2 // derived: two rows of the list
    readonly property real minimumHeight: content.y + minimumList + Metrics.gap8 + foot.height // derived: what sits over the list, its floor and the foot
    onPlaceChanged: if (content.item) { content.item.positionViewAtBeginning(); content.item.currentIndex = 0 }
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
    Flow {
        id: count
        y: bar.height + Metrics.gap12
        width: parent.width
        spacing: Metrics.gap14
        BarIconButton { objectName: "devicePlayerBack"; visible: view.device.can_back === true; glyph: Icons.chevronLeft; tip: I18n.tr("Back", I18n.rev); enabled: !view.busy; onClicked: view.backend.deviceBack() }
        Repeater {
            model: [
                { name: "devicePlayerCount", shown: true, text: [view.device.location, view.noun, view.device.bytes_text].filter(Boolean).join(" · ") },
                { name: "devicePlayerNoCover", shown: (view.device.no_cover || 0) > 0, text: I18n.trCount("{} album has no cover on the player", "{} albums have no cover on the player", Math.max(0, view.device.no_cover || 0), I18n.rev) },
                { name: "devicePlayerIncomplete", shown: view.device.complete === false, text: I18n.tr("The player holds more files than Chilpa lists at once.", I18n.rev) }
            ]
            Text {
                required property var modelData
                objectName: modelData.name
                visible: modelData.shown
                width: Math.min(implicitWidth, count.width)
                height: Metrics.button28
                verticalAlignment: Text.AlignVCenter
                text: modelData.text
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                font.capitalization: Font.AllUppercase
                font.pointSize: Type.label
                font.weight: Type.semibold
                font.letterSpacing: Type.labelTracking
                color: Theme.color.textSecondary
            }
        }
    }
    KeyedModel { id: items; keyField: "id"; items: view.rows }
    Loader {
        id: content
        y: count.y + count.height + Metrics.gap12
        width: parent.width
        height: Math.max(0, foot.y - y - Metrics.gap8)
        sourceComponent: view.grid ? cards : lines
    }
    Text {
        objectName: "devicePlayerEmpty"
        anchors.centerIn: content
        width: Math.max(0, content.width - Metrics.gap16 * 2) // derived: padding on both sides
        visible: view.rows.length === 0
        text: view.device.query ? I18n.tr("No matching music.", I18n.rev) : I18n.tr("Nothing on the player in this view.", I18n.rev)
        wrapMode: Text.WordWrap
        horizontalAlignment: Text.AlignHCenter
        font.pointSize: Type.body
        color: Theme.color.textSecondary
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
            readonly property real track: Math.max(0, width - Metrics.gap16) // derived: the scrollbar's gutter
            readonly property int columns: Math.max(1, Math.floor((track + Metrics.gridGap) / (DeviceLayout.tileWidth + Metrics.gridGap)))
            cellWidth: Math.max(1, Math.floor(track / columns))
            cellHeight: cellWidth - Metrics.gridGap + DeviceLayout.tileText + Metrics.gap22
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
    Column {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        spacing: Metrics.gap8
        Item {
            visible: pager.visible
            width: parent.width
            height: pager.height
            DevicePager { id: pager; anchors.right: parent.right; controlPrefix: "devicePlayer"; page: view.device.page || 0; pages: view.device.pages || 1; busy: view.busy; onPageAsked: page => view.backend.devicePage(page) }
        }
        DeviceNotice { objectName: "deviceStageError"; width: parent.width; visible: checks.visible && view.stageFailed && !!view.error; error: view.stageFailed ? view.error : null; busy: view.busy }
        Rectangle { visible: checks.visible; width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
        Flow {
            id: checks
            objectName: "devicePlayerChecked"
            visible: view.unstaged > 0
            width: parent.width
            spacing: Metrics.gap12
            Text {
                objectName: "devicePlayerCheckedCount"
                width: Math.min(implicitWidth, checks.width)
                height: Metrics.pillHeight
                verticalAlignment: Text.AlignVCenter
                // The checked bytes count the staged files too; they are said only when every check is still here.
                text: [I18n.trCount("{} file checked", "{} files checked", view.unstaged, I18n.rev), view.unstaged === view.device.checked_count ? view.device.checked_bytes : ""].filter(Boolean).join(" · ")
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Type.row
                font.weight: Type.semibold
                color: Theme.color.textPrimary
            }
            PillButton {
                objectName: "deviceStageRemovals"
                text: I18n.tr("Remove from device", I18n.rev)
                maximumWidth: checks.width
                enabled: !view.busy
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: view.stage()
            }
            PillButton {
                objectName: "deviceClearChecks"
                kind: "ghost"
                text: I18n.tr("Clear", I18n.rev)
                maximumWidth: checks.width
                enabled: !view.busy
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: view.backend.clearDeviceChecks()
            }
        }
        Text { visible: checks.visible; width: parent.width; wrapMode: Text.WordWrap; text: I18n.tr("Nothing is deleted yet: removals wait in Changes until you approve them.", I18n.rev); textFormat: Text.PlainText; font.pointSize: Type.small; color: Theme.color.textSecondary }
    }
    CutTextTips { watching: view }
}
