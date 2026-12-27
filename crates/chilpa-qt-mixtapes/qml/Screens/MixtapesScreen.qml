import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "../Components"
import "../Patterns"
import "../Theme/MixtapeOrder.js" as MixtapeOrder

// Every collection of the listener's, as cards or as a list. They are read
// when the page opens and when one of them changes.
Item {
    id: page
    clip: true
    // The grid and the list keep a place each.
    readonly property var scrollView: views.item
    readonly property string scrollScope: view

    property string order: SettingsModel.kept("ui.collections.order") || "custom"
    property string view: SettingsModel.kept("ui.collections.view") === "list" ? "list" : "grid"
    property int attempt: 0
    readonly property var said: JSON.parse(Mixtapes.catalog(Mixtapes.rev + attempt) || "{}")
    readonly property string error: said.error || ""
    // While the library is held, as by an upgrade the window opened under,
    // there is nothing to read. Only a list that failed is read again when
    // the library changes.
    Connections { target: Library; function onRevChanged() { if (page.error !== "") page.attempt++ } }
    readonly property var all: said.collections || []
    readonly property var shown: MixtapeOrder.shown(all, head.text, order)

    function open(mixtape) { Navigation.go("collection", mixtape.id) }
    function play(mixtape) { Mixtapes.use(mixtape.id, "[]", "play") }
    function menu(mixtape, item, x, y) {
        const at = item.mapToItem(page, x, y), index = all.findIndex(one => one.id === mixtape.id)
        // Moved among those a search leaves, it would seem to stay.
        actions.show(mixtape, at.x, at.y, order === "custom" && head.text.trim() === "" ? { first: index === 0, last: index === all.length - 1 } : undefined)
    }

    // What the listener looks for starts at the top; a change to one of them
    // leaves the page where it was.
    readonly property string chosen: [head.text, order].join("\u001f")
    onChosenChanged: Qt.callLater(startOver)
    function startOver() {
        if (!views.item) return
        Visit.moved(views.item)
        rows.reconcile()
        views.item.positionViewAtBeginning()
    }
    KeyedModel { id: rows; items: page.shown }

    ScreenHead {
        x: head.x; y: head.y; width: head.width
        visible: !head.visible
        title: head.title
    }
    CollectionHead {
        id: head
        objectName: "mixtapesHead"
        // With none, the one thing to do is in the middle of the page.
        visible: page.all.length > 0
        x: Metrics.contentX; y: Metrics.contentTop
        width: page.width - Metrics.contentHorizontalMargins
        title: I18n.tr("Collections", I18n.rev)
        count: I18n.trCount("{} collection", "{} collections", page.all.length, I18n.rev)
        placeholder: I18n.tr("Search", I18n.rev)
        order: page.order
        orders: [
            { value: "custom", text: I18n.tr("Custom", I18n.rev), fixed: true },
            { value: "name", text: I18n.tr("Name", I18n.rev) },
            { value: "items", text: I18n.tr("Number of items", I18n.rev), descending: true },
            { value: "updated", text: I18n.tr("Recently updated", I18n.rev), descending: true }
        ]
        onOrderPicked: value => { page.order = value; SettingsModel.keep("ui.collections.order", value) }

        SegmentedControl {
            objectName: "mixtapesView"
            anchors.verticalCenter: parent.verticalCenter
            options: [{ glyph: Icons.list, tip: I18n.tr("List", I18n.rev) }, { glyph: Icons.layoutGrid, tip: I18n.tr("Grid", I18n.rev) }]
            current: page.view === "grid" ? 1 : 0
            onActivated: index => { page.view = index === 1 ? "grid" : "list"; SettingsModel.keep("ui.collections.view", page.view) }
        }
        PillButton {
            objectName: "mixtapesNew"
            anchors.verticalCenter: parent.verticalCenter
            kind: "primary"
            glyph: Icons.plus
            text: I18n.tr("New collection", I18n.rev)
            onClicked: Mixtapes.editAsked(0)
        }
    }

    Loader {
        id: views
        active: page.all.length > 0
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: head.bottom
        anchors.topMargin: Metrics.gap12
        anchors.bottom: parent.bottom
        sourceComponent: page.view === "grid" ? cards : lines
    }
    Component {
        id: cards
        MixtapeCards {
            id: grid
            objectName: "mixtapesGrid"
            model: rows
            label: head.title
            onOpened: mixtape => page.open(mixtape)
            onPlayed: mixtape => page.play(mixtape)
            onMenuAsked: (mixtape, card, x, y) => page.menu(mixtape, card, x, y)
            delegate: PlaylistCard {
                id: card
                required property var entry
                required property int index
                name: entry.name
                detail: entry.counted
                art: entry.cover
                covers: entry.covers
                glyph: Icons.stack2
                collageRadius: Metrics.radiusCard
                canPlay: entry.count > 0
                onActivated: over.take(Qt.NoModifier)
                onPlayed: grid.played(entry)
                onMenuAsked: (x, y) => grid.menuAsked(entry, card, x, y)
                MixtapeCardOver { id: over; view: grid; drawn: card }
            }
        }
    }
    Component {
        id: lines
        ListView {
            objectName: "mixtapesList"
            leftMargin: Metrics.contentX
            rightMargin: Metrics.contentX
            bottomMargin: Metrics.contentBottom
            spacing: Metrics.gap2
            clip: true
            model: rows
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8; bottomClearance: Metrics.floatingPlayerClearance }
            delegate: MixtapeLine {
                id: line
                required property var entry
                required property int index
                width: ListView.view.width - Metrics.contentHorizontalMargins
                rowIndex: index
                mixtape: entry
                onOpened: page.open(entry)
                onPlayed: page.play(entry)
                onMenuAsked: (x, y) => page.menu(entry, line, x, y)
            }
        }
    }

    Text {
        objectName: "mixtapesNoMatch"
        visible: page.all.length > 0 && page.shown.length === 0
        anchors.top: views.top
        anchors.topMargin: Metrics.section
        anchors.horizontalCenter: parent.horizontalCenter
        width: head.width
        horizontalAlignment: Text.AlignHCenter
        text: I18n.tr("No results found", I18n.rev)
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
    Column {
        objectName: "mixtapesUnread"
        visible: page.error !== ""
        anchors.centerIn: parent
        width: Math.min(head.width, Metrics.settingsMaxWidth)
        spacing: Metrics.gap12
        Text {
            objectName: "mixtapesError"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: page.error
            textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        PillButton { objectName: "mixtapesRetry"; anchors.horizontalCenter: parent.horizontalCenter; text: I18n.tr("Retry", I18n.rev); onClicked: page.attempt++ }
    }
    Loader {
        active: page.error === "" && page.all.length === 0
        anchors.centerIn: parent
        width: Math.min(head.width, Metrics.playlistModalWidth)
        sourceComponent: MixtapesEmpty { width: parent.width; onBegun: Mixtapes.editAsked(0) }
    }

    MixtapeMenu { id: actions }
}
