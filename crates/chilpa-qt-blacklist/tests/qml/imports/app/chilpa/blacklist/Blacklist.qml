pragma Singleton
import QtQuick

// The blacklist's bridge for the tests: it keeps what it was asked, in
// order, and answers from what a test sets. Nothing is hidden, no album
// menu has an entry and nothing is a genre unless a test says so.
QtObject {
    property int rev: 0
    property bool loading: false
    property string document: ""
    property int tab: 0
    property string query: ""
    property var asked: []
    // Names of the hidden artists; genres by route key, as `genre` answers.
    property var artists: []
    property var genres: ({})
    property var albumEntries: []
    property var targets: ({})
    signal changed(string what, bool hidden)
    signal arrived()

    function note(what) { asked = asked.concat([what]) }
    function reload() { note("reload") }
    function setTab(next) { tab = next; note("tab:" + next) }
    function search(words) { if (words === query) return; query = words; note("search:" + words) }
    function setEnabled(on) { note("enabled:" + on) }
    function clearAll() { note("clear:" + tab) }
    function remove(kind, key) { note("remove:" + kind + ":" + key) }
    function artistBlocked(name, at) { return artists.indexOf(name) >= 0 }
    function toggleArtist(name, origin) { note("artist:" + name + "@" + origin) }
    function albumMenu(album, at) { return JSON.stringify(albumEntries) }
    function call(act, album) { note(act + "@" + album) }
    function genre(key, at) { return JSON.stringify(genres[key] || {}) }
    function toggleGenre(key) { note("genre:" + key) }
    function summary(at) { return JSON.stringify({ enabled: true, artists: artists.length, albums: 0, genres: 0 }) }
    function target(kind, key) { return JSON.stringify(targets[kind + ":" + key] || {}) }
}
