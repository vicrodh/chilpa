import QtQuick
import app.chilpa
import "../Theme"

// I share the album grid's pointer actions and source badge presentation.
QtObject {
    id: interaction
    property Item grid
    // Only a grid that ends the page reaches under the floating player, and its
    // scrollbars stop above it.
    readonly property real playerClearance: grid.scrollView.bottomMargin >= Metrics.contentBottom ? Metrics.floatingPlayerClearance : 0
    // Measured after delegate layout: a shelf's height also takes part in its
    // rows' viewport and quick-view geometry, so a binding cannot read them.
    property real measuredShelfHeight: 0
    readonly property var shelfShape: grid && grid.shelf ? [grid.rowHeight, grid.scrollView.contentItem.children] : []
    onShelfShapeChanged: if (grid && grid.shelf) shelfSizing.restart()
    readonly property Timer shelfSizing: Timer {
        interval: 0
        onTriggered: interaction.measuredShelfHeight = interaction.shelfHeight(interaction.grid.scrollView, interaction.grid.rowHeight)
    }
    function shelfHeight(view, rowHeight) {
        // Internal ListView items can follow the viewport's height. Only
        // album delegates contribute, including their open quick view.
        let tallest = rowHeight
        for (const item of view.contentItem.children)
            if (item.first !== undefined) tallest = Math.max(tallest, item.height)
        return tallest
    }
    function clicked(at, albumId, title, modifiers, available) {
        if (!available)
            AlbumActions.explain(albumId)
        else if (!grid.isRound(albumId) && (modifiers !== 0 || AlbumActions.selectedCount > 0))
            grid.model.select(at, modifiers === 0 ? 1 : modifiers)
        else if (!grid.isRound(albumId) && !grid.list && SettingsModel.quickViewClick)
            toggleQuick(at)
        else {
            grid.model.prepareOpen(at)
            grid.open(albumId, title)
        }
    }

    function toggleQuick(at) {
        grid.model.prepareOpen(at)
        grid.model.expanded = grid.model.expanded === at ? -1 : at
    }

    function badges(albumId, rev) {
        if (albumId === 0)
            return []
        let found = JSON.parse(AlbumActions.sources(albumId, rev) || "[]")
        if (albumId > 0 && found.length === 0)
            found = [{ local: true }]
        if (albumId > 0 && !(grid.model && grid.model.mixed) && !found.some(s => !s.local))
            return []
        return found.map(s => s.local && !s.icon ? Object.assign({}, s, { icon: "qrc:/qt/qml/app/chilpa/kit/assets/logo.png" }) : s)
            .filter((s, at, all) => all.findIndex(o => o.icon === s.icon) === at)
    }
}
