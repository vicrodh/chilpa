import QtQuick
import QtTest
import app.chilpa
import "../../qml/Screens"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Every navigation builds the page again. Back from an album or an artist,
// a page returns to the card it was left at (issue 78); a new visit, such as
// Show in Library with a new query, starts at the first card.
TestCase {
    name: "LibraryPlace"
    when: windowShown
    visible: true
    width: 1280; height: 720

    KitPatterns.PageTransition {
        id: pages
        anchors.fill: parent
        sourceComponent: screen === "library" ? library : screen === "artists" ? artists : screen === "albums" ? albums : away
    }
    Component { id: library; LibraryScreen {} }
    Component { id: albums; AlbumsScreen {} }
    Component { id: artists; ArtistsScreen {} }
    Component { id: away; Item {} }

    readonly property var screens: [{tag: "library", away: "0\u001falbum\u001f7\u001f", from: "0\u001ftags\u001f0\u001f"},
        {tag: "artists", away: "0\u001fartist\u001f0\u001fArtist 40", from: "0\u001fhome\u001f0\u001f"},
        {tag: "albums", away: "0\u001falbum\u001f7\u001f", from: "0\u001fhome\u001f0\u001f"}]
    function init() { KitPrimitives.Visit.kept = ({}); Motion.reduced = true }
    function cleanup() { Library.clear() }
    // The tracks without an album, as the bridge fills them after the list is shown.
    function loose(page) {
        tryVerify(() => page.scrollView !== null && page.scrollScope === "albumless", 5000, "the loose tracks are shown")
        const view = page.scrollView
        if (view.model.count === 0) for (let at = 0; at < 200; ++at)
            view.model.append({trackId: at + 1, rowKind: 0, number: 0, title: "Loose " + at, artist: "Solo", album: "", sourceName: "", duration: "0:01",
                plays: 0, quality: "WAV", tier: 2, available: true, playing: false, selected: false, headerLabel: "", headerMeta: "", art: ""})
        tryVerify(() => view.contentHeight > 1500 + view.height, 5000, "the list has room to scroll")
        return view
    }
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
            const grid = findChild(page, screen === "albums" ? "albumsPageGrid" : "libraryAlbums")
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

    // The loose tracks keep their own place: Back returns to it, and the
    // records beside them keep theirs.
    function test_back_returns_the_loose_tracks_to_their_place() {
        const here = place("library", 6)
        const records = scrolled("library", here)
        Library.showAlbumless(true)
        const view = loose(pages.item)
        compare(view.contentY - view.originY + view.topMargin, 0, "the loose tracks start at the top")
        view.contentY = view.originY - view.topMargin + 1500
        open(screens[0].away)
        const back = loose(open(here))
        tryVerify(() => Math.abs(back.contentY - back.originY + back.topMargin - 1500) < 1, 5000, "Back returns to the track left")
        Library.showAlbumless(false)
        tryCompare(fill("library", pages.item), "contentY", records, 5000, "the records keep their own place")
    }

    function offset(view) { return view.contentY - view.originY + view.topMargin }
    // Records read again right after Back reached the card, as a pane's choice reads them, are the
    // page's own answer: it starts at its top, and so does every answer after it.
    function test_records_read_again_right_after_back_start_at_the_top() {
        const here = place("albums", 8), contentY = scrolled("albums", here)
        open(screens[2].away)
        const view = fill("albums", open(here)), rows = findChild(pages.item, "albumsPageGrid").model
        tryCompare(view, "contentY", contentY, 5000)
        rows.clear(); rows.append({first: 0, span: 1, group: "", revision: 0})
        wait(3000)
        rows.clear(); fill("albums", pages.item); wait(100)
        compare(offset(view), 0, "the next answer starts at its top")
    }
    // Back to fewer records than where the page was left: the place waits for the rest. A click on
    // the page ends that wait, and the records that come after leave the view where it is.
    function test_a_click_while_the_place_waits_leaves_the_view_there() {
        scrolled("albums", place("albums", 9))
        open(screens[2].away)
        const page = open(place("albums", 9)), grid = findChild(page, "albumsPageGrid")
        tryVerify(() => grid.columns > 0); grid.model.append({first: 0, span: grid.columns, group: "", revision: 0})
        tryVerify(() => page.parent.scroll.pending === 1500, 5000, "the place waits for its records")
        const there = offset(grid.scrollView)
        mouseClick(page, 10, 10)
        fill("albums", page); wait(100)
        compare(offset(grid.scrollView), there, "the view stays where the user has been looking")
    }

    // Every visit keeps a place, so places alone are bounded: the one kept longest ago goes,
    // the place in view stays as it is kept again, and what else a screen keeps is never a place.
    function test_places_are_bounded_and_the_one_kept_longest_ago_goes() {
        const before = KitPrimitives.Visit.kept, Visit = KitPrimitives.Visit
        Visit.kept = ({})
        Visit.keep("tracks.typed", "live")
        Visit.place("first visit", 10)
        Visit.place("current visit", 20)
        for (let i = 0; i < 998; ++i) Visit.place("visit " + i, i)
        Visit.place("current visit", 30)
        Visit.place("visit 998", 998)
        compare(Visit.places, 1000)
        compare(Visit.recall("first visit", -1), -1, "the place kept longest ago went")
        compare(Visit.recall("current visit", -1), 30, "a place kept again is the newest")
        compare(Visit.recall("visit 0", -1), 0)
        compare(Visit.recall("tracks.typed", ""), "live", "a typed filter is not a place, and stays")
        Visit.kept = before
    }
}
