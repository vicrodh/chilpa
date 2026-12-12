import QtQuick
import QtTest
import app.chilpa
import app.chilpa.playlists
import "../../qml/Screens"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Every navigation builds the Playlist Manager again. Back returns it to the
// card it was left at, and a folder opened on it keeps a place of its own.
TestCase {
    id: test
    name: "PlaylistManagerPlace"
    when: windowShown
    visible: true
    width: 960; height: 600

    KitPatterns.PageTransition {
        id: pages
        anchors.fill: parent
        sourceComponent: screen === "playlistManager" ? manager : away
        Keys.onPressed: test.keysPassed++
    }
    Component { id: manager; PlaylistManagerScreen { route: parent?.pageRoute || "" } }
    Component { id: away; Item {} }

    property var stored: []
    property var all: []
    // The playlists in folder 9: as many as the page's own, so its rows alone could hold the page's place.
    property var inner: []
    property int keysPassed: 0
    function initTestCase() {
        stored = PlaylistManager.rows
        for (let id = 1; id <= 200; ++id) all.push(Object.assign({}, stored[0], {id: id, name: "Playlist " + id}))
        for (let id = 1; id <= 150; ++id) inner.push(Object.assign({}, stored[0], {id: 1000 + id, name: "Inner " + id, folder_id: 9}))
        Motion.reduced = true
    }
    function cleanupTestCase() { PlaylistManager.rows = stored }
    function init() { KitPrimitives.Visit.kept = ({}); PlaylistManager.rows = all.concat(inner) }
    // As ScreenHost builds it: the route ends in the visit it is.
    function place(visit) { return "0\u001fplaylistManager\u001f0\u001f\u001f" + visit }
    function go(route) {
        pages.route = route
        tryCompare(pages, "committedRoute", route)
        tryCompare(pages, "phase", "content")
        return pages.item
    }
    function shown(page) {
        tryVerify(() => page.scrollView && page.scrollView.contentHeight > page.scrollView.height + 1200, 5000, "the page has room to scroll")
        return page.scrollView
    }
    function offset(view) { return view.contentY - view.originY + view.topMargin }

    function test_back_returns_the_manager_to_its_place() {
        const page = go(place(2))
        const view = shown(page)
        view.contentY = view.originY - view.topMargin + 1200
        go("0\u001fhome\u001f0\u001f\u001f3")
        const back = go(place(2))
        verify(back !== page, "the page is built again")
        tryVerify(() => Math.abs(offset(shown(back)) - 1200) < 1, 5000, "Back returns to the card it was left at: " + offset(back.scrollView))
    }

    // Leaving the folder, its rows are still on the page for a moment: the page's place is
    // reached on the page's own rows, once they have come, and stays.
    function test_a_folder_opened_on_the_page_keeps_its_own_place() {
        const page = go(place(5))
        const view = shown(page)
        view.contentY = view.originY - view.topMargin + 1200
        page.enterFolder(9, "Folder")
        tryVerify(() => page.rows[0].name === "Inner 1" && Math.abs(offset(shown(page))) < 1, 5000, "a folder opens at its first card")
        page.leaveFolder()
        compare(page.rows[0].name, "Playlist 1")
        tryVerify(() => Math.abs(offset(shown(page)) - 1200) < 1, 5000, "the page returns to the card it was left at: " + offset(page.scrollView))
        wait(300)
        compare(offset(page.scrollView), 1200, "and stays there")
    }

    // The grid and the list each keep their own place: the list never opens at the grid's pixels.
    function test_the_grid_and_the_list_keep_a_place_each() {
        const page = go(place(6)), grid = shown(page)
        grid.contentY = grid.originY - grid.topMargin + 1200
        page.grid = false
        tryVerify(() => page.scrollView !== grid && page.scrollView.count > 0, 5000)
        wait(100)
        compare(offset(shown(page)), 0, "the list opens at its own place, its top")
        page.scrollView.contentY = page.scrollView.originY - page.scrollView.topMargin + 600
        page.grid = true
        tryVerify(() => Math.abs(offset(shown(page)) - 1200) < 1, 5000, "the grid returns to its place: " + offset(page.scrollView))
        page.grid = false
        tryVerify(() => Math.abs(offset(shown(page)) - 600) < 1, 5000, "and the list to its own: " + offset(page.scrollView))
    }

    // A search typed right after Back returned the page to its place: its answer starts at the top.
    function test_a_search_inside_the_window_starts_at_the_top() {
        const view = shown(go(place(8)))
        view.contentY = view.originY - view.topMargin + 1200
        go("0\u001fhome\u001f0\u001f\u001f9")
        const back = go(place(8))
        tryVerify(() => Math.abs(offset(shown(back)) - 1200) < 1, 5000, "Back returns to the place")
        PlaylistManager.rows = all.slice(0, 120)
        findChild(back, "playlistSearch").text = "Playlist 1"
        wait(200)
        compare(offset(back.scrollView), 0, "the answer starts at its top")
    }

    // Back to a page shorter than where it was left: the place waits for rows. A click on the page
    // ends that wait, so the rows read again after it show from their top, not at the place; the
    // click itself still opens the card it was on, and the keys still reach the search.
    function test_a_click_on_a_page_still_on_its_way_leaves_it_there() {
        const view = shown(go(place(10)))
        view.contentY = view.originY - view.topMargin + 1200
        go("0\u001fhome\u001f0\u001f\u001f11")
        PlaylistManager.rows = all.slice(0, 12)
        const back = go(place(10)), grid = back.scrollView
        tryVerify(() => grid.count === 12 && back.parent.scroll.pending === 1200, 5000, "the place waits for its rows")
        Playlists.opened = 0
        mouseClick(grid.itemAtIndex(11))
        compare(Playlists.opened, 12, "the click opens the card it was on")
        PlaylistManager.rows = all; back.reload()
        wait(200)
        compare(offset(grid), 0, "the place does not come back over the click")
        const field = findChild(back, "playlistSearch")
        mouseClick(field); keyClick("p")
        compare(field.text, "p", "the keys reach the search")
    }
    // The keyboard brought into the page, or a wheel anywhere on it, ends a place on its way too;
    // a key the page does not take goes on past it, and the wheel still scrolls the list under it.
    function test_the_user_s_keyboard_or_wheel_ends_a_place_on_its_way_data() {
        return [{tag: "keyboard", visit: 12, input: page => { page.forceActiveFocus(); keysPassed = 0; keyClick(Qt.Key_F7); compare(keysPassed, 1, "a key the page does not take goes on") }},
            {tag: "wheel on the head", visit: 14, input: page => mouseWheel(page, 20, 20, 0, 120)},
            {tag: "wheel on the list", visit: 16, input: page => { const at = offset(page.scrollView); mouseWheel(page.scrollView, 100, 100, 0, 120); tryVerify(() => offset(page.scrollView) < at, 2000, "the list scrolls") }}]
    }
    function test_the_user_s_keyboard_or_wheel_ends_a_place_on_its_way(data) {
        const view = shown(go(place(data.visit)))
        view.contentY = view.originY - view.topMargin + 1200
        go("0\u001fhome\u001f0\u001f\u001f" + (data.visit + 1))
        PlaylistManager.rows = all.slice(0, 12)
        const back = go(place(data.visit))
        tryVerify(() => back.scrollView.count === 12 && back.parent.scroll.pending === 1200, 5000, "the place waits for its rows")
        tryVerify(() => offset(back.scrollView) > 0, 2000, "the end shows meanwhile")
        data.input(back)
        compare(back.parent.scroll.pending, -1, "the input is the user's")
    }
}
