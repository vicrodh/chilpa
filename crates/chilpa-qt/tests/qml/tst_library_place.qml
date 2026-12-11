import QtQuick
import QtTest
import app.chilpa
import "../../qml/Screens"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Every navigation builds the page again. Back from an album or an artist,
// Library and Artists return to the card they were left at (issue 78); a new
// visit, such as Show in Library with a new query, starts at the first card.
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

    readonly property var screens: [{tag: "library", away: "0\u001falbum\u001f7\u001f", from: "0\u001ftags\u001f0\u001f"},
        {tag: "artists", away: "0\u001fartist\u001f0\u001fArtist 40", from: "0\u001fhome\u001f0\u001f"}]
    function init() { KitPrimitives.Visit.kept = ({}); Motion.reduced = true }
    function cleanup() { Library.clear() }
    // As ScreenHost builds it: the route ends in the visit it is.
    function place(screen, visit) { return "0\u001f" + screen + "\u001f0\u001f\u001f" + visit }
    function open(route) {
        pages.route = route
        tryCompare(pages, "committedRoute", route)
        tryCompare(pages, "phase", "content")
        return pages.item
    }
    // The bridge fills a new page after it is mounted; the stub is filled by hand.
    function fill(screen, page) {
        let view = findChild(page, "artistsPageGrid")
        if (screen === "artists") {
            findChild(page, "artistsPageModel").albums = 300
        } else {
            const grid = findChild(page, "libraryAlbums")
            tryVerify(() => grid.columns > 0)
            grid.model.albums = 300
            for (let first = 0; first < 300; first += grid.columns)
                grid.model.append({first: first, span: Math.min(grid.columns, 300 - first), group: "", revision: 0})
            view = grid.scrollView
        }
        tryVerify(() => view.contentHeight > 1500 + view.height, 5000, "the page has room to scroll")
        return view
    }
    function scrolled(screen, route) {
        const view = fill(screen, open(route))
        view.contentY = view.originY - view.topMargin + 1500
        return view.contentY
    }

    function test_back_returns_the_page_to_its_place_data() { return screens }
    function test_back_returns_the_page_to_its_place(data) {
        const here = place(data.tag, 2)
        const contentY = scrolled(data.tag, here)
        const before = pages.item
        open(data.away)
        const after = open(here)
        verify(after !== before, "the page is built again")
        tryCompare(fill(data.tag, after), "contentY", contentY, 5000, "the page returns to the card it was left at")
        compare(KitPrimitives.Visit.recall(here.split("\u001f").slice(1).join("\u001f"), -1), 1500)
    }

    function test_a_new_visit_starts_at_the_top_data() { return screens }
    function test_a_new_visit_starts_at_the_top(data) {
        scrolled(data.tag, place(data.tag, 2))
        open(data.from)
        // Show in Library: a new query, then a new visit to Library.
        if (data.tag === "library") Library.applyQuery("tag:\"Live\"")
        const page = open(place(data.tag, 4))
        const view = fill(data.tag, page)
        wait(100)
        compare(view.contentY - view.originY + view.topMargin, 0, "a new visit starts at the first card")
        compare(page.parent.scroll.pending, -1, "nothing is left to restore")
    }
}
