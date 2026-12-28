import QtQuick
import app.chilpa
import app.chilpa.kit
ListModel {
    // The rows the results page reads, as the bridge gives them.
    // One text is answered before whoever asks can hear of it.
    property string rowsJsonText: text === "answered early" ? '[{"kind": 3, "section": "albums", "title": "Early", "albumId": 1}]' : "[]"
    property int count: JSON.parse(rowsJsonText).filter(row => row.kind > 0).length
    function rowsJson() { return rowsJsonText }
    function keepPreview(on) { SettingsModel.keep("navigation.searchPreview", on ? "true" : "false"); Prefs.changed() }
    property string text: ""
    property string source: "all"
    property bool selectionPending: false
    property string selectionError: ""
    property string requestedAction: ""
    signal navigated(string kind, string target, int id, string token)
    signal playlistReady(string tracks)
    function menuJson(index) { return "[]" }
    function releaseNavigation(token) {}
    function releaseMenu() {}
    function menuAct(action) { requestedAction = action }
    function pickMenu() { selectionPending = true }
    function pollSelection() {}
    function cancelSelection() { selectionPending = false; selectionError = "" }
    function refresh() {}
    property string scope: "all"
    property string qualityFilter: ""
    property bool hideExplicit: false
    function act(index, action) {}
    // What the bar of chosen songs asked for, as the bridge would take it.
    property var actedSongs: null
    property var pickedSongs: []
    function actSongs(keys, action, label) { actedSongs = {keys: JSON.parse(keys), act: action, label: label} }
    function collectMenu() { return "the menu's" }
    function collectSongs(keys) { return JSON.parse(keys).join() }
    function pickSongs(keys) { pickedSongs = JSON.parse(keys) }
}
