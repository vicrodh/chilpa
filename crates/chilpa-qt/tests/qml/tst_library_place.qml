import QtQuick
import QtTest
import app.chilpa
import "../../qml/Screens"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Every navigation builds the page again. Back from an album or an artist,
// Library and Artists return to the card they were left at, not to the first
// one (issue 78).
TestCase {
    name: "LibraryPlace"
    when: windowShown
    visible: true
    width: 1280; height: 720

    KitPatterns.PageTransition {
        id: pages
        anchors.fill: parent
        sourceComponent: screen === "library" ? library : screen === "artists" ? artists : away
    }
    Component { id: library; LibraryScreen {} }
    Component { id: artists; ArtistsScreen {} }
    Component { id: away; Item {} }

    function open(route) {
        pages.route = route
        tryCompare(pages, "committedRoute", route)
        tryCompare(pages, "phase", "content")
        return pages.item
    }
    // The bridge fills a new page after it is mounted; the stub is filled by hand.
    function fill(screen, page) {
        if (screen === "artists") {
            findChild(page, "artistsPageModel").albums = 300
            return findChild(page, "artistsPageGrid")
        }
        const grid = findChild(page, "libraryAlbums")
        tryVerify(() => grid.columns > 0)
        grid.model.albums = 300
        for (let first = 0; first < 300; first += grid.columns)
            grid.model.append({first: first, span: Math.min(grid.columns, 300 - first), group: "", revision: 0})
        return grid.scrollView
    }

    function test_back_returns_the_page_to_its_place_data() {
        return [{tag: "library", away: "0\u001falbum\u001f7\u001f"}, {tag: "artists", away: "0\u001fartist\u001f0\u001fArtist 40"}]
    }
    function test_back_returns_the_page_to_its_place(data) {
        KitPrimitives.Visit.kept = ({})
        Motion.reduced = true
        const place = "0\u001f" + data.tag + "\u001f0\u001f"
        const before = open(place)
        let view = fill(data.tag, before)
        tryVerify(() => view.contentHeight > 1500 + view.height, 5000, "the page has room to scroll")
        view.contentY = view.originY - view.topMargin + 1500
        const contentY = view.contentY
        open(data.away)
        const after = open(place)
        verify(after !== before, "the page is built again")
        view = fill(data.tag, after)
        tryCompare(view, "contentY", contentY, 5000, "the page returns to the card it was left at")
        compare(KitPrimitives.Visit.recall(place, -1), 1500)
    }
}
