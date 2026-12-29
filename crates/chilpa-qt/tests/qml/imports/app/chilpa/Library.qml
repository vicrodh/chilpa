pragma Singleton
import QtQuick
QtObject {
    property string summary: ""; property string order: "artist"; property bool busy: false
    property string showing: "3 songs"
    property string countDetails: ""
    property int listeningRev: 0
    property string albumOrder: "artist"; property int rev: 0; property int contentRev: 0; property int remoteRev: 0; property int remoteArtRev: 0
    property var queries: ["", "", "", "", "", "", "", "", "", ""]
    property var sourceKeys: []; property var sourceLabels: []; property var sourceCounts: []; property var sourceIcons: []
    property var excludedSources: []; property var qualities: []; property var formats: []
    property bool albumless: false
    function showAlbumless(on) { albumless = on; busy = true; Qt.callLater(() => { busy = false; ++rev }) }
    property bool extraFiltered: false; property bool favoritesOnly: false; property bool groupVersions: false
    property var chosen: []
    function clearColumn(column) { chosen.push([column, ""]) }
    function clear() { albumless = false; queryText = ""; extraFiltered = false; queries = ["", "", "", "", "", "", "", "", "", ""] }
    function searchColumn(column, text) {
        const at = ["year", "genre", "label", "composer", "rating", "artist", "album", "bits", "rate", "tag"].indexOf(column)
        if (at < 0) return
        const next = queries.slice()
        next[at] = text
        queries = next
    }
    property var asked: []
    function toggleFilter(kind, key) { asked = asked.concat([[kind, key]]) }
    function resetExtra() {}
    function groupAlbums(on) { groupVersions = on }
    property var apart: ({}); property var keptApart: []
    function albumApart(id) { return apart[id] === undefined ? -1 : apart[id] }
    function keepAlbumApart(id, on) { keptApart = keptApart.concat([[id, on]]) }
    property bool groupSources: true
    function groupCopies(on) { groupSources = on }
    property string queryText: ""
    property int applied: 0
    function applyQuery(text) { queryText = text; ++applied; return "" }
}
