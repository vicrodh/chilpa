import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// Sync: what goes to the player. Saved selections by kind, in capitals, as
// cards with a check over the cover or as a list, with a search; one opens
// to its tracks under its trail. At the foot, how many are checked, whether
// unchecked music leaves too, the pages, and Review changes, with the reason
// when the storage is missing.
Item {
    id: pane
    property var backend: null
    property var document: ({})
    property var status: ({})
    property var music: ({})
    property bool busy: false
    property bool narrow: false
    property bool grid: true
    signal reviewAsked()
    signal layoutAsked(bool grid)
    readonly property bool opened: !!music.source && music.source !== "recorded"
    // Review changes asks for a task: it waits for a storage, for the task that runs and for a recovery.
    readonly property bool reviewable: document.can_review === true && !busy && status.error?.recovery !== true
    readonly property var kinds: [{ value: "all", text: I18n.tr("All", I18n.rev) }, { value: "playlists", text: I18n.tr("Playlists", I18n.rev) }, { value: "queries", text: I18n.tr("Queries", I18n.rev) },
        { value: "tracks", text: I18n.tr("Albums & tracks", I18n.rev) }, { value: "podcasts", text: I18n.tr("Podcasts", I18n.rev) }]
    readonly property string kind: document.selection_kind || "all"
    readonly property string kindText: (kinds.find(option => option.value === kind) || kinds[0]).text
    // Whole numbers whatever the facade sends: a count never negative, a page inside its pages.
    readonly property real total: Math.max(0, Math.floor(Number(document.selection_total) || 0))
    readonly property int pages: Math.max(1, Math.floor(Number(document.selection_pages) || 1))
    readonly property int page: Math.min(pages - 1, Math.max(0, Math.floor(Number(document.selection_page) || 0)))
    readonly property string shown: I18n.trArgs("{} shown", [String(total)], I18n.rev)
    // One count on screen at a time: first on one line, under the option when the foot stacks.
    component SelectedCount: Text { property bool stackedOne: false; objectName: stackedOne === tools.stacked ? "deviceSelectedCount" : ""; width: Math.min(implicitWidth, foot.width); height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight; text: pane.document.selected || ""; textFormat: Text.PlainText; font.pointSize: Type.row; font.weight: Type.semibold; color: Theme.color.textPrimary }

    // The bar and the count over the list, with the gap under them.
    readonly property real over: head.height + Metrics.gap12
    // A short pane folds the bar and the count into the list: they scroll away with it and come back with it.
    readonly property bool folded: height - foot.height - Metrics.gap12 - over < selections.floor
    // The keyboard reaching the bar after the list scrolled it away brings it back.
    readonly property bool barFocused: { for (let item = Window.activeFocusItem; item; item = item.parent) if (item === head) return true; return false }
    onBarFocusedChanged: if (barFocused && head.y < 0) selections.toTop()
    // Opening a selection or going back hides the view that had the keys: the other one takes them.
    property bool keepFocus: false
    onOpenedChanged: if (keepFocus) {
        keepFocus = false
        Qt.callLater(() => (opened ? browser : selections).takeFocus())
    }
    Item {
        id: frame
        visible: !pane.opened
        width: parent.width
        height: Math.max(0, foot.y - Metrics.gap12)
        clip: pane.folded
        // Before the list in the tree, so Tab reaches the bar first; over it on screen while folded.
        Item {
            id: head
            objectName: "deviceSelectionHead"
            z: 1
            width: parent.width
            height: count.y + count.height
            y: {
                const list = selections.list
                if (!pane.folded || !list) return 0
                return -Math.min(pane.over, Math.max(0, list.contentY - list.originY + list.topMargin))
            }
            DeviceViewBar {
                id: bar
                width: parent.width
                prefix: "deviceSelection"
                tabs: pane.kinds
                tab: pane.kind
                grid: pane.grid
                query: pane.document.filter || ""
                placeholder: I18n.tr("Find music or saved selections…", I18n.rev)
                narrow: pane.narrow
                busy: pane.busy
                onTabAsked: value => pane.backend.selectionKind(value)
                onLayoutAsked: grid => pane.layoutAsked(grid)
                onSearchEdited: text => pane.backend.filter(text)
            }
            Text {
                id: count
                objectName: "deviceSelectionCount"
                y: bar.height + Metrics.gap12
                width: Math.min(implicitWidth, head.width)
                text: pane.shown
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.capitalization: Font.AllUppercase
                font.pointSize: Type.label
                font.weight: Type.semibold
                font.letterSpacing: Type.labelTracking
                color: Theme.color.textSecondary
            }
        }
        DeviceSelection {
            id: selections
            y: pane.folded ? 0 : pane.over
            width: parent.width
            height: Math.max(0, parent.height - y)
            topMargin: pane.folded ? pane.over : 0
            rows: pane.document.options || []
            grid: pane.grid
            busy: pane.busy
            label: [pane.kindText, pane.shown].join(" · ")
            place: [pane.kind, pane.page, pane.document.filter || ""].join("/")
            waiting: pane.busy && ["loading", "discovering", "releasing"].includes(pane.status.phase) ? pane.status.label || I18n.tr("Loading…", I18n.rev) : ""
            onToggled: id => pane.backend.toggle(id)
            onOpened: id => { pane.keepFocus = true; pane.backend.browse(id) }
        }
    }
    DeviceBrowser {
        id: browser
        visible: pane.opened
        width: parent.width
        height: Math.max(0, foot.y - Metrics.gap12)
        trail: [I18n.tr("Sync", I18n.rev), pane.kindText].join(" › ")
        document: pane.opened ? pane.music : ({})
        busy: pane.busy
        onAlbumAsked: id => pane.backend.openBrowserAlbum(id)
        onBackAsked: { pane.keepFocus = true; pane.backend.browserBack() }
        onFilterEdited: text => pane.backend.filterBrowser(text)
        onViewAsked: view => pane.backend.browserView(view)
        onPageAsked: at => pane.backend.browserPage(at)
        onReloadAsked: pane.backend.reloadBrowser()
    }
    Column {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        spacing: Metrics.gap8
        Rectangle { width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
        Flow {
            id: tools
            // What the foot asks for on one line. A window too narrow for it stacks the lines closer,
            // the option on its own line and the count with the pages and Review under it.
            readonly property real natural: selected.implicitWidth + pruning.implicitWidth + (pager.visible ? pager.implicitWidth : 0) + review.implicitWidth + Metrics.gap16 * 3 // derived: four pieces and their gaps
            readonly property bool stacked: natural > width
            width: parent.width
            spacing: stacked ? Metrics.gap8 : Metrics.gap16
            SelectedCount { id: selected; visible: text !== "" && !tools.stacked }
            CircleCheck {
                id: pruning
                objectName: "deviceRemoveUnselected"
                width: Math.min(implicitWidth, foot.width)
                text: I18n.tr("Also remove music files no longer selected", I18n.rev)
                Accessible.name: text
                Accessible.description: I18n.tr("Unselected playlists are removed after approval. Enable this option to remove unselected music too.", I18n.rev)
                checked: pane.status.remove_unselected === true
                enabled: !pane.busy
                onClicked: pane.backend.removals(!pane.status.remove_unselected)
                HoverHandler { enabled: pruning.visible; onHoveredChanged: hovered ? TipState.show(pruning.Accessible.description, pruning) : TipState.hide(pruning) }
                Component.onDestruction: TipState.hide(pruning)
            }
            SelectedCount { stackedOne: true; visible: text !== "" && tools.stacked }
            DevicePager {
                id: pager
                objectName: "deviceSelectionPager"
                visible: !pane.opened && pane.pages > 1
                controlPrefix: "deviceSelections"
                page: pane.page
                pages: pane.pages
                busy: pane.busy
                onPageAsked: page => pane.backend.selectionPage(page)
            }
            PillButton {
                id: review
                objectName: "devicePreview"
                kind: "primary"
                text: I18n.tr("Review changes", I18n.rev)
                maximumWidth: foot.width
                enabled: pane.reviewable
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.description: pane.document.can_review === true ? "" : pane.document.storage_notice || ""
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: { pane.backend.preview(false); pane.reviewAsked() }
            }
        }
        Text { objectName: "deviceSyncStorageNotice"; width: parent.width; visible: pane.document.can_review !== true && text !== ""; text: pane.document.storage_notice || ""; textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.small; color: Theme.color.textSecondary }
    }
}
