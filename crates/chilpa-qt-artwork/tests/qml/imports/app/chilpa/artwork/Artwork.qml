pragma Singleton
import QtQuick

// The artwork bridge as the tests see it: what a test sets is what it says,
// and each request is counted.
QtObject {
    property int rev: 0
    property var chosenAlbums: ({})
    property var addresses: ({})
    property var artists: ({})
    property var labels: ({})
    property var removedLabels: ({})
    property var genres: ({})
    property var genreHeaders: ({})
    property var asked: []
    function follow() { rev++ }
    function albumChosen(albumId, rev) { return chosenAlbums[albumId] === true }
    function albumAddress(albumId, rev) { return addresses[albumId] || "" }
    function chooseAlbum(albumId) { asked = asked.concat(["choose " + albumId]) }
    function forgetAlbum(albumId) { asked = asked.concat(["forget " + albumId]) }
    function saveAlbum(albumId, title) { asked = asked.concat(["save " + albumId]) }
    function artist(name, rev) { return artists[name] || "" }
    function chooseArtist(name) { asked = asked.concat(["choose " + name]) }
    function forgetArtist(name) { asked = asked.concat(["forget " + name]) }
    function saveArtist(name, shown) { asked = asked.concat(["save " + name]) }
    function label(name, rev) { return labels[name] || "" }
    function labelRemoved(name, rev) { return removedLabels[name] === true }
    function chooseLabel(name) { asked = asked.concat(["choose label " + name]) }
    function removeLabel(name) { asked = asked.concat(["remove label " + name]); labels = ({}); removedLabels = ({[name]: true}); rev++ }
    function lookForLabel(name) { asked = asked.concat(["look for label " + name]); removedLabels = ({}); rev++ }
    function genre(key, revision) { return genres[key] || "" }
    function chooseGenre(key) { asked = asked.concat(["choose genre " + key]) }
    function forgetGenre(key) { asked = asked.concat(["forget genre " + key]) }
    function genreHeader(key, revision) { return genreHeaders[key] || "" }
    function chooseGenreHeader(key) { asked = asked.concat(["choose genre header " + key]) }
    function forgetGenreHeader(key) { asked = asked.concat(["forget genre header " + key]) }
}
