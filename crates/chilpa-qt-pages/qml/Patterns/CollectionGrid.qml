import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// A plugin collection as cards. Only the row count is virtualized; each card
// reads its entry from the collection's window. The screen's header and
// footer frame the cards, as in the list.
AlbumGrid {
    id: grid

    // The screen: its `about`, `decode` and `seekViewport`, and where a menu is placed.
    required property var page
    required property var collection
    required property var actions
    property Component pageHeader: null

    windowCount: collection.count
    cardDelegate: Component {
        CollectionTile {
            required property int index
            readonly property int at: (parent?.first || 0) + index
            x: Metrics.cardRing + index * (grid.cardWidth + Metrics.gridGap)
            y: parent?.lead || 0
            visible: !!parent && index < parent.span
            readonly property var entryData: parent && grid.collection ? grid.page.decode(grid.collection.entry(at, grid.collection.revision)) : ({})
            width: grid.cardWidth
            entry: entryData
            plugin: grid.page.about.plugin || ""
            active: grid.page.activePage && parent?.onScreen === true
            enabled: !!entryData.rowToken
            favorites: grid.page.about.actions?.favorite === true
            favoriteBusy: !!entryData.rowToken && grid.actions.favoriteAction?.token === entryData.rowToken
            playable: ["track", "album", "playlist"].includes(entryData.kind)
            expanded: grid.actions.quickIndex === at
            cardId: expanded ? grid.actions.quickAction.cardId || 0 : grid.actions.prepared.ref === entryData.ref ? grid.actions.prepared.cardId || 0 : 0
            onOpened: grid.actions.openItem(entryData, at)
            onQuickRequested: grid.actions.requestQuick(entryData, at)
            onPlayRequested: grid.actions.requestAction(entryData, "play", 0, 0, false, at)
            onMenuRequested: (x, y) => { const point = mapToItem(grid.page, x, y); grid.actions.showMenu(entryData, point.x, point.y, at) }
            onFavoriteRequested: on => grid.actions.requestAction(entryData, "favorite", 0, 0, on, at)
        }
    }
    // The first card starts one selection ring under the controls, as in the albums grid.
    header: Component {
        Loader {
            sourceComponent: grid.pageHeader
            onLoaded: item.below = Metrics.gap12 + Metrics.cardRing
        }
    }
    onColumnsChanged: Qt.callLater(page.seekViewport)
}
