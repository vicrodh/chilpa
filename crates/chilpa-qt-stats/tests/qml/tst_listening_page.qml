import QtQuick
import QtTest
import app.chilpa
import app.chilpa.stats
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Theme"
import "../../qml/Screens"

// One host for the three listening pages: its own route picks the page, the
// ranking gets its route's key, and the recap hands its scroll up.
TestCase {
    name: "ListeningPage"
    when: windowShown
    visible: true
    width: 1200
    height: 900

    Component { id: pageOf; ListeningPage { width: 1200; height: 900 } }

    function route(screen, key) { return ["1", screen, "0", key].join("\u001f") }

    function test_the_route_picks_the_page() {
        const history = createTemporaryObject(pageOf, this, { page: route("listeningHistory", "") })
        compare(history.screen, "listeningHistory")
        verify(history.scrollView === null, "the history keeps no scroll of its own")
        const recap = createTemporaryObject(pageOf, this, { page: route("listeningRecap", "") })
        verify(recap.scrollView !== null && recap.scrollView.contentY !== undefined, "the recap's scroll is handed up")
        const ranking = createTemporaryObject(pageOf, this, { page: route("listeningRanking", "albums"), routeKey: "albums" })
        compare(ranking.children[0].item.kind, "albums")
    }
}
