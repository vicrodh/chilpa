import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "../Components"
import "../Patterns"
import "../Theme/MixtapeItems.js" as MixtapeItems

// One collection: what it is, and its items as a list, as cards or as rows
// that open. It is read when the page opens and when it changes, and nothing
// on the network is asked for it until the tracks of an item are.
Item {
    id: page
    clip: true
    // Each view keeps a place of its own (ScrollMemory). It is told once the
    // heading over it has its height: until then the view moves by itself,
    // and that would be kept in the place of where the listener left it.
    readonly property var scrollView: ready && ready === view ? ready : null
    readonly property var view: views.item ? views.item.view : null
    property var ready: null
    readonly property string scrollScope: kept.view

    // Its own route's, not the window's: while it leaves, the window is
    // already somewhere else.
    property int mixtapeId: parent?.routeId || 0
    property int visit: -1
    readonly property var said: Mixtapes.shown === mixtapeId ? JSON.parse(Mixtapes.page || "{}") : ({})
    readonly property bool read: (said.id || 0) > 0
    readonly property var items: said.items || []
    readonly property var kinds: MixtapeItems.kept(kept.kinds, MixtapeItems.kinds(items))
    readonly property var sources: MixtapeItems.kept(kept.sources, MixtapeItems.sources(items).map(source => source.id))
    readonly property var shown: MixtapeItems.shown(items, tools.typed, kept.order, kinds, sources)
    readonly property bool movable: kept.order === "custom" && tools.typed === "" && tools.filters === 0
    readonly property string art: said.cover || (said.covers || [])[0] || ""
    readonly property bool contrasted: SettingsModel.albumHeader !== "off" && art !== "" && !Theme.ambient

    property bool made: false
    function arrive() { if (made && mixtapeId !== 0) { selection.clear(); tools.clear(); ask() } }
    // While the library is held, as by an upgrade the window opened under,
    // there is nothing to read. Only a page that failed is asked for again
    // when the library changes, also if it did before the failure arrived.
    property int askedAt: 0
    function ask() { askedAt = Library.rev; visit = Mixtapes.open(mixtapeId) }
    function askAgain() { if (made && said.error && askedAt !== Library.rev) ask() }
    onSaidChanged: Qt.callLater(askAgain)
    Connections { target: Library; function onRevChanged() { page.askAgain() } }
    Component.onCompleted: { made = true; arrive() }
    Component.onDestruction: Mixtapes.leave(visit)
    onMixtapeIdChanged: arrive()

    function use(ids, action) { Mixtapes.use(mixtapeId, JSON.stringify(ids), action) }
    function change(command) { Mixtapes.change(JSON.stringify(Object.assign({ id: mixtapeId }, command))) }
    function open(entry, index, modifiers) {
        if (selection.active || modifiers & (Qt.ControlModifier | Qt.MetaModifier | Qt.ShiftModifier)) selection.take(index, modifiers)
        else Mixtapes.openItem(entry.id)
    }
    function menu(entry, item, x, y) {
        const at = item.mapToItem(page, x, y), index = items.findIndex(one => one.id === entry.id), several = selection.ids.length > 1 && selection.ids.includes(entry.id)
        itemMenu.show(entry, several ? selection.ids : [entry.id], several ? selection.plays : entry.available,
            movable ? { first: index === 0, last: index === items.length - 1 } : null, at.x, at.y)
    }
    // Only while they stand in the listener's order, where a row's place is
    // the item's.
    function move(entry, to) { change({ do: "move_item", item: entry.id, to: to }) }

    MixtapeLook { id: kept; objectName: "mixtapeLook"; mixtapeId: page.mixtapeId }
    MixtapeSelection { id: selection; objectName: "mixtapeSelection"; shown: page.shown }
    MixtapeColumns { id: cells; width: heading.width }
    MixtapeModel { id: keyed }
    // A change of the collection moves the rows it touches, and the others
    // stay as they are. Another order, search or filter lays them again:
    // moving a thousand of them one by one takes seconds.
    readonly property string sought: JSON.stringify([kept.order, tools.typed, kinds, sources])
    property string laid: ""
    onShownChanged: laying.restart()
    // A timer goes away with the page, and `Qt.callLater` would come after.
    Timer { id: laying; interval: 0; onTriggered: page.lay() }
    function lay() {
        if (laid !== sought) { laid = sought; keyed.clear() }
        keyed.follow(shown)
    }

    AlbumHeaderBackground {
        width: page.width
        y: heading.y - Metrics.contentTop
        height: Metrics.contentTop + hero.height + Metrics.gap16
        art: LocalPaths.toUrl(page.art)
        mode: SettingsModel.albumHeader
    }
    // It goes up with the rows, whichever view has them. A view at its top
    // stays there when the heading grows; one that was moved is left alone.
    readonly property real headHeight: Metrics.contentTop + heading.height + (kept.view === "grid" ? Metrics.gap16 : Metrics.gap8)
    property bool atTop: true
    // Where the top was: until `land` it is still that one, though the heading
    // over it has already grown.
    property real landed: 0
    // The first frame lays them out, and nobody sees it.
    property bool laidOut: false
    FrameAnimation {
        running: !!page.view && page.ready !== page.view
        onRunningChanged: if (running) reset()
        onTriggered: if (currentFrame > 1) { page.land(); page.ready = page.view; page.laidOut = true }
    }
    onHeadHeightChanged: if (atTop) Qt.callLater(land)
    function land() { if (view) { view.forceLayout(); view.positionViewAtBeginning(); landed = view.originY; atTop = true } }
    Connections {
        target: page.view
        function onContentYChanged() { page.atTop = target.contentY <= Math.max(target.originY, page.landed) + 1 } // derived: less than a pixel off is the top
    }
    // It is made before the rows, where Tab reaches it, and drawn over them.
    Column {
        id: heading
        z: 1
        visible: page.read
        opacity: page.laidOut ? 1 : 0
        x: Metrics.contentX
        y: Metrics.contentTop + (!page.atTop && page.view?.headerItem ? page.view.headerItem.y - page.view.contentY : 0)
        width: page.width - Metrics.contentHorizontalMargins
        spacing: Metrics.gap16

        PlaylistHeader {
            id: hero
            objectName: "mixtapeHero"
            width: parent.width
            name: page.said.name || ""
            sourceName: I18n.tr("Collection", I18n.rev)
            art: MixtapeArt { radius: Metrics.radiusCard; glyphSize: Metrics.iconPlay; own: page.said.cover || ""; covers: page.said.covers || [] }
            actionsTip: I18n.tr("More actions", I18n.rev)
            meta: page.said.counted || ""
            description: page.said.description || ""
            canPlay: page.items.length > 0
            contrasted: page.contrasted
            onPlay: page.use([], "play")
            onShuffle: page.use([], "shuffle")
            onContext: (left, top) => { const at = hero.mapToItem(page, left, top); actions.show(page.said, at.x, at.y) }
        }
        MixtapeTools {
            id: tools
            objectName: "mixtapeTools"
            visible: page.items.length > 0
            width: parent.width
            items: page.items
            look: kept
            kinds: page.kinds
            sources: page.sources
            selecting: selection.active
            onMixAsked: { mixer.active = true; mixer.item.show(page.mixtapeId, page.said.name) }
            onSelectToggle: if (selection.active) selection.clear(); else selection.active = true
        }
        MixtapeRowsHead { objectName: "mixtapeRowsHead"; visible: kept.view !== "grid" && page.shown.length > 0; width: parent.width; columns: cells }
        Text {
            objectName: "mixtapeNothing"
            visible: page.read && page.shown.length === 0
            width: parent.width
            topPadding: Metrics.section
            horizontalAlignment: Text.AlignHCenter
            text: page.items.length === 0 ? I18n.tr("No items yet. Add records, tracks and playlists from their menus.", I18n.rev) : I18n.tr("No results found", I18n.rev)
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
    }
    Loader {
        id: views
        anchors.fill: parent
        active: page.read
        opacity: page.scrollView ? 1 : 0
        sourceComponent: kept.view === "grid" ? cards : lines
        onLoaded: { page.atTop = true; Qt.callLater(page.land) }
    }
    Component {
        id: lines
        MixtapeRows {
            rows: keyed
            label: page.said.name || ""
            headHeight: page.headHeight
            columns: cells
            expandable: kept.view === "expanded"
            movable: page.movable
            selecting: selection.active
            picked: selection.picked
            onOpened: (entry, index, modifiers) => page.open(entry, index, modifiers)
            onPlayed: entry => page.use([entry.id], "play")
            onMenuAsked: (entry, row, x, y) => page.menu(entry, row, x, y)
            onMoved: (entry, to) => page.move(entry, to)
        }
    }
    Component {
        id: cards
        MixtapeCards {
            id: grid
            objectName: "mixtapeCards"
            model: keyed
            label: page.said.name || ""
            header: Item { height: page.headHeight; width: 1 }
            selecting: selection.active
            picked: selection.picked
            onOpened: (entry, index, modifiers) => page.open(entry, index, modifiers)
            onPlayed: entry => page.use([entry.id], "play")
            onMenuAsked: (entry, card, x, y) => page.menu(entry, card, x, y)
            delegate: PlaylistCard {
                id: card
                required property var entry
                required property int index
                name: entry.title
                detail: [entry.artist, entry.label].filter(Boolean).join(" · ")
                art: entry.cover
                origin: MixtapeItems.badge(entry.source)
                glyph: MixtapeItems.glyph(Icons, entry.kind)
                collageRadius: Metrics.radiusCard
                canPlay: entry.available && !selection.active
                opacity: entry.available ? 1 : Metrics.disabledOpacity
                onActivated: over.take(Qt.NoModifier)
                onPlayed: grid.played(entry)
                onMenuAsked: (x, y) => grid.menuAsked(entry, card, x, y)
                MixtapeCardOver { id: over; view: grid; drawn: card; why: card.entry.why }
            }
        }
    }

    Column {
        visible: (page.said.error || "") !== ""
        anchors.centerIn: parent
        width: Math.min(heading.width, Metrics.settingsMaxWidth)
        spacing: Metrics.gap12
        Text {
            objectName: "mixtapeUnread"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: page.said.error || ""
            textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        PillButton { objectName: "mixtapeRetry"; anchors.horizontalCenter: parent.horizontalCenter; text: I18n.tr("Retry", I18n.rev); onClicked: page.ask() }
    }

    Column {
        z: 2
        anchors.horizontalCenter: parent.horizontalCenter
        y: page.height - height - Metrics.selectionBottom
        spacing: Metrics.gap8
        MixtapeUndoBar { objectName: "mixtapeUndoBar"; anchors.horizontalCenter: parent.horizontalCenter; maximumWidth: heading.width }
        MixtapeSelectionBar {
            objectName: "mixtapeSelectionBar"
            visible: selection.ids.length > 0
            anchors.horizontalCenter: parent.horizontalCenter
            maximumWidth: heading.width
            mixtapeId: page.mixtapeId
            ids: selection.ids
            plays: selection.plays
            onRemoveAsked: page.change({ do: "remove", items: selection.ids })
            onFinished: selection.clear()
        }
    }
    Shortcut { sequence: "Escape"; enabled: selection.active && !InputLayers.blocksShortcuts(page.Window.window); onActivated: selection.clear() }
    Shortcut { sequence: StandardKey.SelectAll; enabled: page.shown.length > 0 && !InputLayers.blocksShortcuts(page.Window.window); onActivated: selection.all() }

    MixtapeMenu { id: actions; onItsPage: true }
    MixtapeItemMenu {
        id: itemMenu
        mixtapeId: page.mixtapeId
        onRemoveAsked: ids => page.change({ do: "remove", items: ids })
        onMoveAsked: step => page.move(item, page.items.findIndex(one => one.id === item.id) + step)
    }
    Loader { id: mixer; objectName: "mixtapeMixLoader"; active: false; source: "../Patterns/MixtapeMix.qml" }
}
