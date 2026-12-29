import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Route, tab, title, query-kind, and visit-memory state for DiscoveryScreen.
QtObject {
    id: state
    property string mode: "genres"
    property string routeKey: ""
    property string visit: ""
    property int tab: 0
    property bool sourceOverride: false
    property var excludedSources: []
    property var about: ({})

    // Labels and Composers open in the view last chosen for each.
    property string viewMode: keptView()
    onModeChanged: viewMode = keptView()
    // It reads the mode itself: what derives from it is not up to date yet when it changes.
    function keptView() { return (mode === "labels" || mode === "composers") && SettingsModel.kept("ui." + mode + ".view") === "sidebar" ? "sidebar" : "grid" }
    function showAs(next) { viewMode = next; SettingsModel.keep("ui." + mode + ".view", next) }

    function decode(key) { try { return JSON.parse(key || "{}") || {} } catch (_) { return {} } }
    readonly property var selected: decode(routeKey)
    readonly property bool detail: !!selected.kind
    readonly property bool work: selected.kind === "work"
    readonly property bool composer: selected.kind === "composer"
    readonly property bool conductor: selected.kind === "conductor"
    readonly property bool ensemble: selected.kind === "ensemble"
    readonly property bool soloist: selected.kind === "soloist"
    readonly property bool roleEntity: conductor || ensemble || soloist
    readonly property bool genre: selected.kind === "genre"
    readonly property bool label: selected.kind === "label"
    readonly property bool overview: genre && tab === 0
    // The tabs of a root page by the mode each one is, in their order; `choices` names them.
    readonly property var rootModes: detail ? [] : [["composers", "periods", "performers"], ["compositions", "instruments"]].find(modes => modes.includes(mode)) || []
    readonly property bool rootTabsVisible: rootModes.length > 0
    readonly property int defaultTab: Math.max(0, rootModes.indexOf(mode))
    readonly property string activeMode: rootModes[tab] || rootModes[0] || mode
    // Tabs that read their own page (chilpa-qt-repertoire) and ask for nothing here.
    readonly property bool repertoire: activeMode === "periods" || activeMode === "performers" || activeMode === "instruments"
    readonly property string rootTitle: mode === "genres" ? I18n.tr("Genres", I18n.rev)
        : mode === "labels" ? I18n.tr("Labels", I18n.rev)
        : mode === "composers" || mode === "periods" ? I18n.tr("Composers", I18n.rev)
        : !detail && about.title ? about.title // the part of the list that was asked for
        : mode === "conductors" ? I18n.tr("Conductors", I18n.rev)
        : mode === "ensembles" ? I18n.tr("Orchestras & Ensembles", I18n.rev)
        : mode === "soloists" ? I18n.tr("Soloists", I18n.rev)
        : I18n.tr("Compositions", I18n.rev)
    readonly property string memory: "discovery." + mode + "." + routeKey + (visit ? "\u001f" + visit : "")
    // The reader resolves inherited sources from the album. Its answer updates the picker without changing the requested route.
    readonly property string collectionKey: work && excludedSources.length + (selected.excluded_sources || []).length > 0
        ? JSON.stringify(Object.assign({}, selected, {excluded_sources: excludedSources}))
        : (mode !== "genres" && mode !== "labels") || selected.albumScope === true && !sourceOverride
        ? routeKey
        : JSON.stringify(Object.assign({}, selected, {excluded_sources: excludedSources}, selected.albumScope ? {albumScope: false} : {}))
    readonly property var breadcrumb: (selected.trail || []).length > 1 ? selected.trail : about.breadcrumb || selected.trail || []
    readonly property bool listing: !detail && !repertoire || composer && tab === 0 || roleEntity && (tab === 0 || tab === 1) || work && tab === 0 || genre && tab === 4
    readonly property bool recordingsListing: work || (roleEntity && tab === 1)
    readonly property bool workTableListing: activeMode === "compositions" || composer || work || (roleEntity && (tab === 0 || tab === 1))
    readonly property string queryKind: recordingsListing ? "recordings" : (roleEntity && tab === 0 ? "compositions" : activeMode)
    // Where a page that opens on compositions goes when it has none of them.
    readonly property int albumsTab: composer ? 1 : roleEntity ? 2 : -1
    // Until its first answer, such a page may still open on its albums.
    property bool landing: false
    readonly property bool needsMetadata: !selected.recording && (listing || genre)
    readonly property var choices: rootTabsVisible ? rootModes.map(root => root === "composers" ? I18n.tr("Composers", I18n.rev) : root === "periods" ? I18n.tr("Periods", I18n.rev)
            : root === "instruments" ? I18n.tr("Instruments", I18n.rev) : root === "performers" ? I18n.tr("Performers", I18n.rev) : I18n.tr("Compositions", I18n.rev))
        : label ? [I18n.tr("Albums", I18n.rev), I18n.tr("Artists", I18n.rev), I18n.tr("Tracks", I18n.rev)]
        : composer ? [I18n.tr("Compositions", I18n.rev), I18n.tr("Albums", I18n.rev), I18n.tr("Tracks", I18n.rev)]
        : roleEntity ? [I18n.tr("Compositions", I18n.rev), I18n.tr("Recordings", I18n.rev), I18n.tr("Albums", I18n.rev)]
        : work ? [I18n.tr("Recordings", I18n.rev), I18n.tr("Albums", I18n.rev)]
        : [I18n.tr("Overview", I18n.rev), I18n.tr("Albums", I18n.rev), I18n.tr("Artists", I18n.rev), I18n.tr("Tracks", I18n.rev), I18n.tr("Subgenres", I18n.rev)]

    // Compositions come first, and most people of a library that is not
    // classical have none: their page opens on the albums it does have. The
    // tab to be on, once an answer without a search is in.
    function landed(text) {
        if (!landing || tab !== 0 || albumsTab < 0 || about.error || text !== "") return tab
        landing = false
        return (about.total || 0) === 0 ? albumsTab : tab
    }

    function loadVisit() {
        const stored = Visit.recall("discovery.visits", {})[memory] || {}
        const positions = Object.assign({}, stored.positions || {})
        let activeTab = stored.tab !== undefined ? stored.tab : defaultTab
        if (genre && stored.version !== 2 && Object.keys(stored).length > 0) {
            const shifted = {}
            for (const key of Object.keys(positions)) shifted[Number(key) + 1] = positions[key]
            return Object.assign({}, stored, {positions: shifted, tab: activeTab + 1})
        }
        return Object.assign({}, stored, {positions: positions, tab: activeTab})
    }

    function saveVisit(payload) {
        // At most 64 visits per window; long route keys remain bounded by the facade.
        const previous = Visit.recall("discovery.visits", {})
        const next = {}
        for (const key of Object.keys(previous).filter(key => key !== memory).slice(-63)) next[key] = previous[key]
        next[memory] = payload
        Visit.keep("discovery.visits", next)
    }

    function openEntry(entry) {
        if (!entry || !entry.kind) return
        if (entry.kind === "group") {
            if (entry.album) Navigation.go("album", entry.album)
            else if (entry.group === "composer" && entry.name) openEntry({kind: "composer", name: entry.name})
            return
        }
        if (entry.kind === "performer") { Navigation.openArtist(entry.name); return }
        if (entry.kind === "label") { Navigation.goKey("labels", JSON.stringify({kind: "label", name: entry.name})); return }
        if (entry.kind === "conductor") { Navigation.goKey("conductors", JSON.stringify({kind: "conductor", name: entry.name})); return }
        if (entry.kind === "ensemble") { Navigation.goKey("ensembles", JSON.stringify({kind: "ensemble", name: entry.name})); return }
        if (entry.kind === "soloist") { Navigation.goKey("soloists", JSON.stringify({kind: "soloist", name: entry.name})); return }
        if (entry.kind === "recording") {
            const base = work ? selected : {kind: "work", name: entry.workTitle || entry.name, work: entry.work || "", composers: entry.composers || []}
            const next = Object.assign({}, base, {recording: entry.recording, recordingTitle: entry.name, performer: entry.artist, album: entry.album})
            Navigation.goKey("compositions", JSON.stringify(next))
            return
        }
        const next = entry.kind === "genre" && entry.key ? Object.assign({}, decode(entry.key)) : {kind: entry.kind, name: entry.name, work: entry.work || "", composers: entry.composers || []}
        // Under an album, a work is that album's recording of it.
        if (entry.kind === "work" && entry.recording) Object.assign(next, {recording: entry.recording, recordingTitle: entry.recordingTitle || "", album: entry.album || 0})
        // What a work opens on is read from the same sources.
        if (entry.kind === "work" && excludedSources.length > 0) next.excluded_sources = excludedSources
        if (entry.kind === "genre") {
            next.trail = (breadcrumb || []).concat([entry.name]); next.excluded_sources = excludedSources
            if (next.albumScope !== undefined) next.albumScope = false
        }
        Navigation.goKey(entry.kind === "genre" ? "genres" : entry.kind === "composer" ? "composers" : "compositions", JSON.stringify(next))
    }
}
