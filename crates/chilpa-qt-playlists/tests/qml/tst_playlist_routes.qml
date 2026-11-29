import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import app.chilpa.playlists
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// The window's host gives the manager and the importer one entry; the route
// the page was made for chooses which one it draws.
TestCase {
    name: "PlaylistRoutes"
    when: windowShown
    visible: true
    width: 960
    height: 600
    PlaylistManagerScreen { id: screen; anchors.fill: parent }
    function route(name) { return ["0", name, "0", ""].join("\u001f") }

    function test_the_import_route_draws_the_importer_and_the_manager_route_the_manager() {
        screen.route = route("playlistImport")
        verify(screen.importing)
        tryVerify(() => findChild(screen, "importPrimary") !== null)
        screen.route = route("playlistManager")
        verify(!screen.importing)
        tryVerify(() => findChild(screen, "importPrimary") === null, 2000, "the importer is gone with its route")
    }
}
