import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Patterns"

// The blacklist's manager, as QBZ 2.1.2 has it
// (views/BlacklistManagerView.qml), with a tab for genres: what is hidden,
// a search over it, the switch that stops hiding without forgetting, and
// Clear All. The head stays; only the rows scroll. The tab and the search
// are the bridge's, so they are where they were when the page comes back.
Item {
    id: page
    readonly property var doc: JSON.parse(Blacklist.document || "{}")
    readonly property string kind: ["artists", "albums", "genres"][Blacklist.tab] || "artists"
    readonly property var section: doc[kind] || ({})
    readonly property int count: section.count || 0
    readonly property var rows: section.rows || []
    // 1 reading (nothing read yet for this tab), 2 the tab is empty, 3
    // nothing matches, 4 the rows.
    readonly property int branch: doc.tab !== Blacklist.tab ? 1 : count === 0 ? 2 : rows.length === 0 ? 3 : 4
    readonly property alias scrollView: body.list

    // The rows are read when the page is shown, after each of the bridge's
    // own actions and, while the page is in sight, when the library says its
    // content moved (a rewrite of what is hidden landed): the catalog's
    // revision does not move for a change that hides nothing new. A page out
    // of sight reads nothing until it is shown again.
    Component.onCompleted: if (visible) Blacklist.reload()
    onVisibleChanged: if (visible) Blacklist.reload()
    Connections {
        target: Blacklist
        function onChanged(what, hidden) { body.settled(what, hidden) }
        function onArrived() { if (Object.keys(body.gone).length > 0) body.gone = ({}) }
    }
    Connections {
        target: Library
        function onContentRevChanged() { if (page.visible) Blacklist.reload() }
    }

    BlacklistHead {
        id: head
        x: Metrics.gap24
        y: Metrics.gap24
        width: page.width - Metrics.gap24 * 2 // derived: padding on both sides
        tab: Blacklist.tab
        query: Blacklist.query
        filtering: page.doc.enabled !== false
        count: page.count
        onTabChosen: (tab) => Blacklist.setTab(tab)
        onSearched: (query) => Blacklist.search(query)
        onSwitched: (on) => Blacklist.setEnabled(on)
        onClearRequested: clear.open()
    }
    BlacklistBody {
        id: body
        x: Metrics.gap24
        anchors.top: head.bottom
        anchors.topMargin: Metrics.gap14
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Metrics.gap24 + Metrics.floatingPlayerClearance
        width: head.width
        branch: page.branch
        tab: Blacklist.tab
        query: Blacklist.query
        rows: page.rows
        scrollbarOverlay: page
        onSelectRequested: (kind, key) => page.open(kind, key)
        onRemoveRequested: (kind, key) => Blacklist.remove(kind, key)
    }
    ConfirmationDialog {
        id: clear
        objectName: "blacklistClearConfirmation"
        destructive: true
        title: I18n.tr("Clear Blacklist?", I18n.rev)
        message: Blacklist.tab === 0 ? I18n.trArgs("This will remove all {} blacklisted artists. This cannot be undone.", [String(page.count)], I18n.rev)
            : Blacklist.tab === 1 ? I18n.trArgs("This will remove all {} blocked albums. This cannot be undone.", [String(page.count)], I18n.rev)
            : I18n.trArgs("This will remove all {} blocked genres. This cannot be undone.", [String(page.count)], I18n.rev)
        confirmText: I18n.tr("Clear All", I18n.rev)
        onConfirmed: Blacklist.clearAll()
    }

    // An entry opens where it lives: its record, its artist's page or its
    // genre. One whose place is gone opens nothing.
    function open(kind, key) {
        const to = JSON.parse(Blacklist.target(kind, key) || "{}")
        if (to.route === "album") Navigation.go("album", to.id)
        else if (to.route === "source" || to.route === "genres") Navigation.goKey(to.route, to.key)
        else if (to.route === "artist") Navigation.openArtist(to.name)
    }
}
