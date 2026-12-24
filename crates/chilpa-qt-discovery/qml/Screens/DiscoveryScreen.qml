import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.artwork
import app.chilpa.discovery
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns" as ArtistUi
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns" as ControlsUi
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Patterns"
import "../Components"
import "qrc:/qt/qml/app/chilpa/blacklist/qml/Components"

Item {
    id: discoveryPage
    property string mode: "genres"
    property string routeKey: ""
    // The route's visit: Back returns to what it held, a new one (a sidebar click) starts anew.
    property string visit: ""
    property int tab: 0
    property real restoredPosition: 0
    property var positions: ({})
    property bool restoring: false
    property bool playSelection: false
    property bool sourceOverride: false
    property string requestedIdentity: ""
    property string viewMode: (mode === "labels" || mode === "composers") && SettingsModel.kept("ui." + mode + ".view") === "sidebar" ? "sidebar" : "grid"
    onModeChanged: viewMode = (mode === "labels" || mode === "composers") && SettingsModel.kept("ui." + mode + ".view") === "sidebar" ? "sidebar" : "grid"

    readonly property var activeExcludedSources: mode === "labels" ? Library.excludedSources : find.excludedSources

    DiscoveryRouteState {
        id: route
        mode: discoveryPage.mode
        routeKey: discoveryPage.routeKey
        visit: discoveryPage.visit
        tab: discoveryPage.tab
        sourceOverride: discoveryPage.sourceOverride
        excludedSources: discoveryPage.activeExcludedSources
        about: discoveryPage.about
    }

    readonly property alias collectionKey: route.collectionKey
    readonly property var about: route.decode(results.document)
    readonly property string queryIdentity: JSON.stringify([route.queryKind, route.collectionKey, find.text, find.sorting, find.grouping, find.scope, find.classical])
    readonly property bool queryPending: route.needsMetadata && (requestedIdentity !== queryIdentity || results.loading || !Array.isArray(about.items))
    readonly property string failure: !queryPending && route.needsMetadata && about.error ? about.error : content.item?.error || ""
    readonly property bool waiting: failure === "" && (queryPending || !content.item || content.item.ready === false)
    readonly property Component contentComponent: route.selected.recording ? recordingParts
        : route.repertoire ? repertoire[route.activeMode] : route.overview ? genreOverview
        : route.listing ? (route.workTableListing ? workTable : (!route.detail && (route.activeMode === "labels" || route.activeMode === "composers") && viewMode === "sidebar") ? sidebarView : navigationList)
        : route.roleEntity ? albums
        : route.label ? (tab === 1 ? artists : tab === 2 ? tracks : albums)
        : route.composer || route.work ? (tab === 1 ? albums : tracks)
        : (tab === 1 ? albums : tab === 2 ? artists : tracks)

    function restore() {
        const state = route.loadVisit()
        positions = state.positions || {}; tab = state.tab || 0; route.landing = state.landing ?? state.version === undefined
        find.text = state.text || ""; find.order = state.order || ""; find.scope = state.scope || "all"; find.classical = state.classical ?? ["compositions", "instruments", "conductors", "ensembles"].includes(mode)
        sourceOverride = state.sourceOverride === true
        find.excludedSources = route.selected.excluded_sources || state.excludedSources || []
        restoredPosition = positions[tab] || state.position || 0; restoring = restoredPosition > 0
        schedule()
    }
    function remember() {
        route.saveVisit({version: 2, landing: route.landing, tab: tab, order: find.order, scope: find.scope, classical: find.classical, sourceOverride: sourceOverride, excludedSources: find.excludedSources, text: find.text, positions: positions, position: positions[tab] || 0})
    }
    function land() { if (!queryPending) changeTab(route.landed(find.text)) }
    onQueryPendingChanged: if (route.landing) Qt.callLater(land)
    function changeTab(next) {
        if (tab === next) return
        tab = next; restoredPosition = positions[next] || 0; restoring = restoredPosition > 0
        remember(); schedule(); Qt.callLater(restoreViewport)
    }
    function restoreViewport() {
        const view = content.item?.scrollView
        if (!view || !content.item.ready || !restoring) return
        view.contentY = Math.max(0, Math.min(restoredPosition, view.contentHeight - view.height))
        restoring = false
    }
    function updateContent() { if (content) content.replace(contentComponent, visible) }
    function schedule() { if (visible) settle.restart() }
    function retry() {
        if (route.needsMetadata && about.error) { requestedIdentity = ""; schedule() }
        else if (content.item?.retry) content.item.retry()
    }
    function open(entry) { route.openEntry(entry) }

    onContentComponentChanged: updateContent()
    Connections {
        target: content.item?.scrollView || null
        function onContentYChanged() { if (!discoveryPage.restoring && !content.retiring) discoveryPage.positions[discoveryPage.tab] = target.contentY }
        function onContentHeightChanged() { Qt.callLater(discoveryPage.restoreViewport) }
    }
    Connections { target: content.item; function onReadyChanged() { Qt.callLater(discoveryPage.restoreViewport) } }
    Component.onCompleted: { restore(); updateContent(); settle.triggered() }
    Component.onDestruction: remember()
    onRouteKeyChanged: { playSelection = false; sourceOverride = false; tab = route.defaultTab; route.landing = true; find.text = ""; find.excludedSources = route.decode(routeKey).excluded_sources || []; if (results) results.cancel(); schedule() }
    onVisibleChanged: {
        if (visible) { restoredPosition = positions[tab] || 0; restoring = restoredPosition > 0 }
        updateContent()
        if (visible) schedule(); else { settle.stop(); results.cancel() }
    }
    Connections {
        target: Library
        function onContentRevChanged() { discoveryPage.schedule() }
        function onRemoteRevChanged() { discoveryPage.schedule() }
        function onRevChanged() { if (discoveryPage.mode === "labels") discoveryPage.schedule() }
        function onExcludedSourcesChanged() { if (discoveryPage.mode === "labels") discoveryPage.schedule() }
    }
    Connections { target: Artwork; function onRevChanged() { discoveryPage.schedule() } }

    DiscoveryModel {
        id: results
        objectName: "discoveryModel"
        onDocumentChanged: {
            const document = route.decode(results.document)
            if (find && Array.isArray(document.excluded_sources) && route.decode(discoveryPage.routeKey).albumScope === true && !discoveryPage.sourceOverride) find.excludedSources = document.excluded_sources
        }
    }
    Timer {
        id: settle
        interval: Motion.searchSettle
        onTriggered: if (discoveryPage.visible && route.needsMetadata) {
            discoveryPage.requestedIdentity = discoveryPage.queryIdentity
            const key = route.collectionKey
            results.request(route.queryKind, key, find.text, JSON.stringify({order: find.sorting, group: find.grouping || undefined, scope: find.scope, classical: find.classicalChoice && find.classical || undefined, excluded_sources: route.decode(key).excluded_sources}), Library.contentRev + (discoveryPage.mode === "labels" ? Library.rev : 0) + Library.remoteRev + Artwork.rev)
        }
    }
    Column {
        id: heading
        x: Metrics.contentX; y: Metrics.contentTop
        width: discoveryPage.width - Metrics.contentX * 2 // derived: content margins
        spacing: Metrics.gap12
        DiscoveryBreadcrumb {
            width: parent.width; visible: route.detail
            title: route.rootTitle; mode: discoveryPage.mode; trail: route.breadcrumb; excludedSources: discoveryPage.activeExcludedSources
        }
        ComposerHeader {
            width: parent.width; visible: route.composer
            name: route.selected.name || ""; about: discoveryPage.about.composer || null; works: discoveryPage.about.works ?? discoveryPage.about.total ?? 0
        }
        DiscoveryTools {
            id: find
            width: parent.width
            title: route.composer ? "" : route.detail ? route.selected.name || route.rootTitle : route.rootTitle
            mode: route.activeMode; listing: route.listing; work: route.recordingsListing; detail: route.detail; composer: route.composer
            repertoire: route.repertoire; overview: route.overview; recording: !!route.selected.recording; genreKey: route.genre && !route.selected.recording ? discoveryPage.routeKey : ""
            viewMode: discoveryPage.viewMode
            tracks: route.detail && !route.roleEntity && discoveryPage.tab === (route.genre ? 3 : 2)
            sources: discoveryPage.about.sources || []
            onViewModeChosen: next => { discoveryPage.viewMode = next; discoveryPage.restoredPosition = discoveryPage.positions[discoveryPage.tab] || 0; discoveryPage.restoring = discoveryPage.restoredPosition > 0; SettingsModel.keep("ui." + discoveryPage.mode + ".view", next) }
            onSourcesChosen: excluded => {
                discoveryPage.sourceOverride = true
                find.excludedSources = excluded; discoveryPage.playSelection = false; discoveryPage.positions = ({}); discoveryPage.restoring = false
                if (content.item?.scrollView) content.item.scrollView.contentY = 0
                discoveryPage.remember(); discoveryPage.schedule()
            }
            onQueryChanged: { discoveryPage.restoring = false; discoveryPage.positions[discoveryPage.tab] = 0; discoveryPage.schedule() }
            onCustomizeRequested: if (content.item?.customize) content.item.customize()
            IconButton {
                id: labelSourcesButton; objectName: "labelSources"; visible: route.activeMode === "labels"
                anchors.verticalCenter: parent.verticalCenter; tip: I18n.tr("Sources", I18n.rev); glyph: Icons.filter; round: true
                checked: Library.excludedSources.length > 0 || labelSourcesPopover.opened
                onClicked: labelSourcesPopover.opened ? labelSourcesPopover.close() : labelSourcesPopover.open()
                ArtistUi.SourcesPopover { id: labelSourcesPopover; objectName: "labelSourcesPopover"; showAlbumGrouping: false; sourcesOnly: true; x: labelSourcesButton.width - width; y: labelSourcesButton.height + Metrics.gap6 }
            }
        }
        BlacklistBanner { objectName: "genreBlacklistBanner"; width: parent.width; kind: "genre"; key: find.genreKey }
        DiscoveryActions {
            width: parent.width; mode: route.activeMode; rootTabs: route.rootTabsVisible
            selected: route.selected; about: discoveryPage.about; choices: route.choices
            tab: discoveryPage.tab; overview: route.overview; loading: discoveryPage.queryPending
            onOpenRequested: entry => discoveryPage.open(entry)
            onTabRequested: tab => { route.landing = false; discoveryPage.changeTab(tab) }
        }
        ControlsUi.CollectionPlayback {
            visible: (route.genre && (discoveryPage.tab === 1 || discoveryPage.tab === 3)) || (route.label && (discoveryPage.tab === 0 || discoveryPage.tab === 2))
            availableWidth: heading.width
            model: visible ? content.item?.collection || null : null
            available: !!model && !content.retiring && !discoveryPage.waiting && content.item.playable
            filtered: discoveryPage.activeExcludedSources.length > 0 || (showRandomAlbum && find.text.trim() !== "") || content.item?.sheetFiltered === true
            showRandomAlbum: (route.genre && discoveryPage.tab === 1) || (route.label && discoveryPage.tab === 0)
            scope: JSON.stringify([route.collectionKey, discoveryPage.tab, find.text, find.sorting])
            label: route.selected.name || route.rootTitle
        }
    }
    RetiringLoader {
        id: content
        objectName: "discoveryContent"
        visible: !discoveryPage.waiting && discoveryPage.failure === ""
        anchors.left: heading.left; anchors.right: heading.right; anchors.top: heading.bottom; anchors.topMargin: Metrics.gap20
        anchors.bottom: parent.bottom; anchors.bottomMargin: Metrics.floatingPlayerClearance // docked, the plane already ends above the player
        onLoaded: Qt.callLater(discoveryPage.restoreViewport)
    }
    Component {
        id: genreOverview
        GenreOverview {
            key: route.collectionKey; filter: find.text; order: find.sorting; name: route.selected.name || ""; about: discoveryPage.about; loading: discoveryPage.queryPending; scrollbarOverlay: discoveryPage
            artistsContent: Component { GenreArtistShelf { key: route.collectionKey; filter: find.text; order: find.sorting
                cards: Component { ArtistUi.ArtistCardGrid { anchors.fill: parent; artists: parent.artists; visible: parent.shown; flow: GridView.FlowTopToBottom; flickableDirection: Flickable.HorizontalFlick } } } }
            customizer: Component { ArtistUi.SectionsCustomizer { objectName: "genreCustomizer"; sizeChoice: false } }
            onActivated: entry => discoveryPage.open(entry)
            onBrowseRequested: section => { discoveryPage.playSelection = false; discoveryPage.changeTab(({albums: 1, artists: 2, tracks: 3, subgenres: 4})[section] || 0) }
            onPlayRequested: { discoveryPage.playSelection = true; discoveryPage.changeTab(3) }
        }
    }
    Component {
        id: navigationList
        DiscoveryIndex {
            kind: route.activeMode; scrollbarOverlay: discoveryPage
            ready: !results.loading && Array.isArray(discoveryPage.about.items)
            dataSource: results
            onActivated: entry => discoveryPage.open(entry)
        }
    }
    Component {
        id: sidebarView
        EntitySidebarBrowser {
            playerClearance: 0 // the content already ends above the player
            entityKind: route.activeMode === "labels" ? "label" : "composer"
            total: results.count; revision: results.revision
            letters: discoveryPage.about.letters || []
            excludedSources: discoveryPage.activeExcludedSources
            scrollbarOverlay: discoveryPage
            query: discoveryPage.requestedIdentity; memory: route.memory
            ready: !results.loading && Array.isArray(discoveryPage.about.items)
            // A composer's count takes loose tracks and every edition, which their records here do not.
            entryAt: (index, rev) => { const raw = route.decode(results.entry(index, rev)); return { name: raw.name || "", detail: raw.name && raw.kind === "label" ? I18n.trCount("{} album", "{} albums", raw.albums || 0, I18n.rev) : "", portrait: raw.portrait || "", raw: raw } }
            seekRange: (first, last) => results.seek(first, last)
            onOpenFullPage: raw => discoveryPage.open(raw)
        }
    }
    Component {
        id: workTable
        DiscoveryWorkTable {
            recordings: route.recordingsListing; workSelection: route.selected
            scrollbarOverlay: discoveryPage; columns: discoveryPage.about.columns || ({})
            ready: !results.loading && Array.isArray(discoveryPage.about.items)
            dataSource: results
            onActivated: entry => discoveryPage.open(entry)
            onQueueRequested: (key, action, label) => results.queue(key, action, label)
        }
    }
    Component { id: albums; DiscoveryAlbums { key: route.collectionKey; filter: find.text; order: find.sorting.replace("name", "title"); scrollbarOverlay: discoveryPage } }
    Component { id: artists; DiscoveryArtists { key: route.collectionKey; filter: find.text; order: find.sorting; cards: Component { ArtistUi.ArtistCardGrid { artists: parent.artists } } } }
    Component { id: tracks; DiscoveryTracks { key: route.collectionKey; autoPlay: discoveryPage.playSelection; showLegacyActions: !route.genre && !route.label; scrollbarOverlay: discoveryPage; onPlayed: discoveryPage.playSelection = false } }
    RepertoireTabs { id: repertoire; page: discoveryPage }
    Component { id: recordingParts; DiscoveryTracks { key: route.collectionKey; recording: true; scrollbarOverlay: discoveryPage } }
    DiscoveryStatus {
        anchors.fill: content; loading: discoveryPage.waiting; failure: discoveryPage.failure
        empty: route.listing && !route.selected.recording && (discoveryPage.about.items || []).length === 0
        emptyText: find.emptyText
        onRetryRequested: discoveryPage.retry()
    }
}
