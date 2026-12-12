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
    name: "PlaylistManagerPlace"
    when: windowShown
    visible: true
    width: 960; height: 600

    KitPatterns.PageTransition {
        id: pages
        anchors.fill: parent
        sourceComponent: screen === "playlistManager" ? manager : away
    }
    Component { id: manager; PlaylistManagerScreen { route: parent?.pageRoute || "" } }
    Component { id: away; Item {} }

    property var stored: []
    function initTestCase() {
        stored = PlaylistManager.rows
        const rows = []
        for (let id = 1; id <= 200; ++id) rows.push(Object.assign({}, stored[0], {id: id, name: "Playlist " + id}))
        PlaylistManager.rows = rows
        Motion.reduced = true
    }
    function cleanupTestCase() { PlaylistManager.rows = stored }
    function init() { KitPrimitives.Visit.kept = ({}) }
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

    function test_a_folder_opened_on_the_page_keeps_its_own_place() {
        const page = go(place(5))
        const view = shown(page)
        view.contentY = view.originY - view.topMargin + 1200
        page.enterFolder(9, "Folder")
        tryVerify(() => Math.abs(offset(shown(page))) < 1, 5000, "a folder opens at its first card")
        page.leaveFolder()
        tryVerify(() => Math.abs(offset(shown(page)) - 1200) < 1, 5000, "the page returns to the card it was left at: " + offset(page.scrollView))
    }
}
