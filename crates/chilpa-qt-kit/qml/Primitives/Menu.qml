import QtQuick
import QtQuick.Controls.Basic as Controls
import "../Theme"

// I keep original entry indices when filtering so labels never change identity.
Controls.Popup {
    id: menu
    PopupInput { surface: menu }
    modal: true
    property bool blocksBackground: modal
    focus: true
    dim: false
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnReleaseOutside
    property var entries: []
    property var footerEntries: []
    signal footerChosen(int index)
    // A binding and not an alias: Qt 6.11.1 refuses an alias into another
    // object's list, and the whole window failed to load on a Mac.
    readonly property var entryItems: list.contentItem ? list.contentItem.children : []
    property string title
    property bool searchable: false
    // Its lines are built the first time it opens, not while it waits closed.
    property bool built: false
    property real heightLimit: Infinity
    property real widthLimit: Metrics.menuMaxWidth
    property Item hotRow: null
    readonly property bool hovering: panelHover.hovered || !!(hotRow && hotRow.hovered)
    readonly property var shown: entries.map((entry, index) => ({entry: entry, original: index})).filter(row => !searchable || !search.text || [row.entry.text, row.entry.detail].join(" ").toLocaleLowerCase().indexOf(search.text.toLocaleLowerCase()) >= 0)
    signal entryHovered(int index, real top)
    signal chosen(int index)
    signal submenu(int index, real top)
    property real widest: Metrics.menuWidth
    TextMetrics { id: textMeasure; font.pointSize: Type.body }
    onEntriesChanged: measure()
    function measure() {
        let width = Metrics.menuWidth
        for (const entry of entries.concat(footerEntries)) {
            textMeasure.text = [entry.text, entry.detail, entry.mark, entry.hint].filter(Boolean).join(" ")
            width = Math.max(width, textMeasure.width + Metrics.menuIconColumn + Metrics.gap16 * 4) // derived: icons and row padding
        }
        widest = width
    }
    function choose(index, top) {
        const row = shown[index]
        if (!row || row.entry.separator || row.entry.note || row.entry.enabled === false) return
        if (row.entry.submenu) { submenu(row.original, top); return }
        if (row.entry.keepOpen !== true) close()
        chosen(row.original)
    }
    // Who opens it with the keyboard shows where the keys start.
    function markChecked() { if (focus) keys.land(keys.checked()) }
    // Its lines and full size at once. Opening does it; who places the menu by
    // its size before opening it asks first.
    function build() {
        built = true
        list.forceLayout()
        contentItem.forceLayout()
    }
    onAboutToShow: {
        build()
        TipState.hide(TipState.target)
        search.text = ""
        list.currentIndex = Math.max(0, shown.findIndex(row => row.entry.checked))
        keys.start()
        if (searchable) Qt.callLater(() => search.focusInput())
    }
    onAboutToHide: keys.forget()
    padding: Metrics.gap4
    margins: Metrics.gap10
    // What the built lines ask for, as they are set: the estimate above, made
    // before they exist, misses a submenu's chevron and a face set wider.
    readonly property real asked: Array.from(entryItems).concat(footer.item ? Array.from(footer.item.children) : []).reduce((wide, line) => Math.max(wide, line.implicitWidth || 0), 0)
    implicitWidth: Math.min(widthLimit, Math.max(widest, asked) + padding * 2) // derived: panel padding
    background: Item {
        Hold {}
        HoverHandler { id: panelHover }
        ElevatedShadow { target: panel; radius: panel.radius }
        Rectangle {
            id: panel
            anchors.fill: parent
            radius: Metrics.radiusMenu
            color: Theme.color.surfaceRaised

            Edge {}
        }
    }
    contentItem: Column {
        id: content
        Keys.onPressed: event => keys.pressed(event)
        Keys.onReleased: event => keys.released(event)
        readonly property real contentHeight: list.contentHeight
        property alias contentY: list.contentY
        spacing: Metrics.gap4
        MenuKeys { id: keys; menu: menu; list: list; footer: footer.item; typing: search.editing }
        Text {
            visible: menu.title !== ""
            width: parent.width
            height: Metrics.menuItem
            leftPadding: Metrics.gap10
            verticalAlignment: Text.AlignVCenter
            text: menu.title
            elide: Text.ElideRight
            font.pointSize: Type.small
            color: Theme.color.textTertiary
        }
        SearchField {
            id: search
            objectName: "optionSearch"
            visible: menu.searchable
            width: parent.width
            placeholder: Theme.searchLabel
            keysFirst: [content]
            onTextChanged: keys.on = null
            onAccepted: keys.take()
            onEscaped: menu.close()
        }
        ListView {
            id: list
            objectName: "menuOptions"
            width: parent.width
            readonly property real room: menu.Controls.Overlay.overlay ? menu.Controls.Overlay.overlay.height : Metrics.menuMaxWidth
            // A select, the menu with a search, takes at most half the window
            // with its search, and never fewer than five rows.
            readonly property real selectRoom: Math.max(Metrics.menuItem * 5, room / 2 - search.height - parent.spacing - menu.padding * 2) // derived: half the window, less the search and the panel's padding
            implicitHeight: Math.min(contentHeight, menu.heightLimit - footer.implicitHeight, room - Metrics.fieldHeightLarge * 3 - footer.implicitHeight, menu.searchable ? selectRoom : Infinity) // derived: fixed footer, search and popup margins
            model: menu.built ? menu.shown : []
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: Controls.ScrollBar {}
            delegate: MenuEntry {
                required property int index
                required property var modelData
                width: list.width
                entry: Object.assign({}, modelData.entry, {focused: index === keys.at || modelData.entry.focused === true})
                onHoveredChanged: if (hovered) { menu.hotRow = this; list.currentIndex = index; if (menu.searchable) keys.point(index, pointer.scenePosition); menu.entryHovered(modelData.original, mapToItem(menu.contentItem, 0, 0).y) }
                onPointerChanged: if (hovered) keys.pointed = pointer.scenePosition
                onClicked: menu.choose(index, menu.y + mapToItem(menu.contentItem, 0, 0).y)
            }
        }
        Text {
            visible: menu.searchable && list.count === 0
            text: Theme.emptySearchLabel
            color: Theme.color.textSecondary
            font.pointSize: Type.body
            padding: Metrics.gap10
        }
        Loader {
            id: footer
            width: parent.width
            active: menu.footerEntries.length > 0
            sourceComponent: Component {
                MenuFooter {
                    width: footer.width
                    entries: menu.footerEntries
                    onChosen: index => { menu.close(); menu.footerChosen(index) }
                }
            }
        }
    }
}
