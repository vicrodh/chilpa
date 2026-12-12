import QtQuick
import QtTest
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// A row clicked takes the keyboard into the page (TrackListPointer calls forceActiveFocus), and the
// page slot keeps its focus for the page built in it next. Back still returns to the place: the
// keyboard coming back into a page is not the user moving it.
TestCase {
    name: "BackAfterFocus"
    when: windowShown
    visible: true
    width: 400; height: 300
    Item { width: 10; height: 10; focus: true }
    PageTransition { id: pages; y: 20; width: 400; height: 280; sourceComponent: screen === "list" ? listPage : screen === "artist" ? flickPage : away }
    Component { id: listPage; Item { property alias scrollView: view
        ListView { id: view; anchors.fill: parent; model: 300; delegate: Rectangle { width: 200; height: 40 } } } }
    Component { id: away; Item {} }
    // As the artist page: a Flickable whose blocks arrive after the page, and a track row that takes the keyboard.
    Component { id: flickPage; Item { property alias scrollView: flick
        Flickable { id: flick; anchors.fill: parent; contentHeight: grown ? 5000 : 0; property bool grown: false
            Timer { interval: 100; running: true; onTriggered: flick.grown = true }
            Rectangle { objectName: "row"; width: 200; height: 40; activeFocusOnTab: true } } } }
    function open(route) { pages.route = route; tryCompare(pages, "committedRoute", route); tryCompare(pages, "phase", "content"); return pages.item }
    function place(screen, visit) { return "0\u001f" + screen + "\u001f0\u001f\u001f" + visit }
    function init() { Visit.kept = ({}); Motion.reduced = true }

    // Back into the slot whose page had the keyboard, two pages later.
    function test_back_into_the_slot_that_had_the_keyboard() {
        const here = place("list", 2)
        let page = open(here)
        page.scrollView.contentY = 1500
        page.scrollView.forceActiveFocus()
        verify(page.scrollView.activeFocus)
        open(place("away", 3))
        open(place("list", 4))
        open(place("away", 5))
        page = open(here)
        wait(300)
        compare(page.scrollView.contentY, 1500, "Back returns to the place")
    }
    // Back right after, into the other slot.
    function test_back_right_after_the_list_had_the_keyboard() {
        const here = place("list", 12)
        let page = open(here)
        page.scrollView.contentY = 1500
        page.scrollView.forceActiveFocus()
        open(place("away", 13))
        page = open(here)
        wait(300)
        compare(page.scrollView.contentY, 1500, "Back returns to the place")
    }
    // The artist page: click a top track, open an album, come Back.
    function test_back_to_a_page_whose_row_had_the_keyboard_data() { return [{tag: "row had the keyboard", focus: true}, {tag: "nothing had it", focus: false}] }
    function test_back_to_a_page_whose_row_had_the_keyboard(data) {
        const here = place("artist", data.focus ? 22 : 32)
        let page = open(here)
        tryVerify(() => page.scrollView.contentHeight === 5000)
        page.scrollView.contentY = 1500
        if (data.focus) findChild(page, "row").forceActiveFocus()
        open(place("away", data.focus ? 23 : 33))
        page = open(here)
        tryVerify(() => page.scrollView.contentHeight === 5000)
        wait(300)
        compare(page.scrollView.contentY, 1500, "Back returns to the place")
    }
}
