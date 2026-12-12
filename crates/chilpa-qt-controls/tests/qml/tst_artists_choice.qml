import QtQuick
import QtTest
import app.chilpa
import "qrc:/qt/qml/app/chilpa/qml/Screens"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Right after Back returned Artists to its card, a filter, an order, a role or the sources the user
// picks is the page's answer: the artists that come for it start at the top, not at the old place.
TestCase {
    name: "ArtistsChoice"
    when: windowShown
    visible: true
    width: 1280; height: 720
    KitPatterns.PageTransition { id: pages; anchors.fill: parent; sourceComponent: screen === "artists" ? artists : away }
    Component { id: artists; ArtistsScreen {} }
    Component { id: away; Item {} }
    function init() { KitPrimitives.Visit.kept = ({}); Motion.reduced = true }
    function cleanup() { Library.excludedSources = [] }
    function place(visit) { return "0\u001fartists\u001f0\u001f\u001f" + visit }
    function open(route) { pages.route = route; tryCompare(pages, "committedRoute", route); tryCompare(pages, "phase", "content"); return pages.item }
    function offset(view) { return view.contentY - view.originY + view.topMargin }
    // The bridge answers after the page is mounted; the stub is filled by hand.
    function fill(page) {
        findChild(page, "artistsPageModel").albums = 300
        tryVerify(() => page.scrollView.contentHeight > 1500 + page.scrollView.height, 5000, "the page has room to scroll")
        return page.scrollView
    }
    function test_a_choice_right_after_back_starts_at_the_top_data() {
        return [{tag: "filter", visit: 2, choose: page => findChild(page, "artistsPageHeading").text = "Artist 4"},
            {tag: "order", visit: 4, choose: page => page.order = "albums"}, {tag: "role", visit: 6, choose: page => page.role = "all"},
            {tag: "sources", visit: 8, choose: () => Library.excludedSources = ["fixture"]}]
    }
    function test_a_choice_right_after_back_starts_at_the_top(data) {
        const view = fill(open(place(data.visit)))
        view.contentY = view.originY - view.topMargin + 1500
        open("0\u001fhome\u001f0\u001f\u001f" + (data.visit + 1))
        const page = open(place(data.visit)), back = fill(page), model = findChild(page, "artistsPageModel")
        tryVerify(() => Math.abs(offset(back) - 1500) < 1, 5000, "Back returns to the card: " + offset(back))
        data.choose(page)
        model.albums = 0; back.contentY = back.originY - back.topMargin
        fill(page); wait(100)
        compare(offset(back), 0, "the answer starts at the top")
    }
}
