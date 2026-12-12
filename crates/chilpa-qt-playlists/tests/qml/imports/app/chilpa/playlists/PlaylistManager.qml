pragma Singleton
import QtQuick
import app.chilpa
import app.chilpa.kit

QtObject {
    property var rows: [{ kind: "Playlist", id: 7, name: "Stored playlist", detail: "", source: "", source_name: "local", artwork_path: "", covers: [], color: "", track_count: 3, play_count: 0, folder_id: null, local: true, visible_sidebar: true }]
    // The source each answer was asked for, as the facade filters by it.
    property string askedSource: ""
    // A folder lists the playlists in it, as the facade does; the top, those in none.
    function json(query, filter, source, order, ascending, folderId) {
        askedSource = source
        return JSON.stringify(rows.filter(row => (folderId ? row.folder_id === folderId : !row.folder_id)
            && (source === "" || source.split(",").some(one => one === "local" ? row.local : row.source === one))))
    }
    function sourcesJson() { return JSON.stringify([...new Set(rows.map(row => row.local ? "local" : row.source))]) }
    // The order each playlist keeps, as the facade does.
    property var trackOrders: ({})
    function trackOrder(id) { return trackOrders[id] || "custom" }
    function setTrackOrder(id, order) { const next = Object.assign({}, trackOrders); next[id] = order; trackOrders = next }
    // The music servers' names and icons, what the page of one of their
    // playlists shows, and how many times their playlists were asked for.
    property var servers: ({})
    function serversJson() { return JSON.stringify(servers) }
    property var serverPlaylists: ({})
    function serverPlaylist(id, rev) { return JSON.stringify(serverPlaylists[id] || {}) }
    property var tagLists: []
    function followsTags(id, rev) { return tagLists.indexOf(id) >= 0 }
    property int serverRefreshes: 0
    function refreshServers() { serverRefreshes++ }
    // What exporting answers, and each playlist it was asked to write where.
    property var exportResult: ({written: 3, left_out: 0, error: ""})
    property var exports: []
    signal exported(string result)
    function exportList(id, plain) { exports = exports.concat([{id: id, plain: plain}]); exported(JSON.stringify(exportResult)) }
    // Emoji and the symbol blocks, as the facade judges a name.
    function nameIsUnusual(name) { return /[\u2190-\u2BFF]|[\uD83C-\uDBFF][\uDC00-\uDFFF]/.test(name) }
    function groupSources(grouped) { Playlists.catalog = Object.assign({}, Playlists.catalog, {group_sources:grouped}); SettingsModel.keep("navigation.groupSourcePlaylists", String(grouped)); Prefs.changed() }
}
