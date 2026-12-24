import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// The tabs of Composers and of Compositions: which there are, what each one
// shows and asks for, and where Back returns.
TestCase {
    id: test
    name: "RootTabs"
    when: windowShown
    visible: true
    width: 1100
    height: 700

    Component { id: screenMaker; DiscoveryScreen { width: 1100; height: 700 } }

    function init() {
        failOnWarning(/ReferenceError|TypeError|Binding loop|invalid context/)
        Visit.kept = ({})
        Navigation.went = []
        I18n.choose("en")
    }
    function cleanup() { I18n.choose("en") }
    function names(page) { return findChild(page, "discoveryTabs").options.map(option => option.text) }
    function people(count) { return Array.from({ length: count }, (_, at) => ({ name: "Composer " + (at + 1), years: "1700–1750", albums: 1, portrait: "" })) }
    function answer(page, count) {
        const model = findChild(page, "repertoireModel")
        model.answer({ sections: Array.from({ length: count }, (_, at) => ({ id: "p" + at, name: "P" + at, years: "1600–1750", total: 30, composers: people(12), works: [], people: [] })) })
        return model
    }

    function test_each_page_has_its_tabs() {
        compare(names(createTemporaryObject(screenMaker, test, { mode: "composers" })), ["Composers", "Periods", "Performers"])
        compare(names(createTemporaryObject(screenMaker, test, { mode: "compositions" })), ["Compositions", "Instruments"])
        verify(!findChild(createTemporaryObject(screenMaker, test, { mode: "genres" }), "discoveryTabs").visible)
    }

    function test_a_tab_that_was_not_opened_asks_for_nothing() {
        const page = createTemporaryObject(screenMaker, test, { mode: "composers" })
        tryVerify(() => findChild(page, "discoveryModel").requests.length > 0)
        verify(!findChild(page, "repertoireModel"))
        mouseClick(findChild(page, "discoveryTabs"), findChild(page, "discoveryTabs").width - Metrics.gap12)
        tryVerify(() => findChild(page, "repertoireModel"))
        compare(page.tab, 2)
        compare(findChild(page, "repertoireModel").asked, ["performers:"])
        page.changeTab(1)
        tryVerify(() => findChild(page, "repertoireModel")?.asked[0] === "periods:")
    }

    function test_no_control_stays_that_does_nothing_there() {
        for (const [mode, tab] of [["composers", 1], ["composers", 2], ["compositions", 1]]) {
            Visit.kept = ({}) // each one opens on its first tab
            const page = createTemporaryObject(screenMaker, test, { mode: mode })
            page.changeTab(tab)
            tryVerify(() => findChild(page, "repertoireModel"))
            answer(page, 2)
            tryCompare(findChild(page, "discoveryContent"), "visible", true)
            for (const control of ["discoverySearch", "discoverySort", "discoveryGroup", "discoveryClassical", "discoveryFilter", "discoveryViewSwitcher"])
                verify(!findChild(page, control).visible, mode + " " + control)
            compare(findChild(page, "discoveryTools").title, mode === "composers" ? "Composers" : "Compositions")
            const asked = findChild(page, "discoveryModel").requests.length
            Library.contentRev++
            wait(Motion.searchSettle * 2)
            compare(findChild(page, "discoveryModel").requests.length, asked, "the list of the other tab is not read behind it")
            compare(findChild(page, "repertoireModel").asked.length, 1, "nor this one again")
        }
    }

    function test_back_returns_to_the_tab_and_its_place() {
        const route = { mode: "composers", visit: "one" }
        const page = createTemporaryObject(screenMaker, test, route)
        page.changeTab(1)
        tryVerify(() => findChild(page, "repertoireModel"))
        answer(page, 12)
        const list = findChild(page, "repertoireSections")
        tryVerify(() => list.contentHeight > list.height * 2)
        list.contentY = 900
        findChild(findChild(page, "section:p3"), "periodHeading").linkClicked()
        compare(Navigation.went, ["periods", "p3"])
        page.destroy()
        tryVerify(() => Object.keys(Visit.recall("discovery.visits", {})).length > 0)
        const again = createTemporaryObject(screenMaker, test, route)
        compare(again.tab, 1)
        tryVerify(() => findChild(again, "repertoireModel"))
        answer(again, 12)
        tryCompare(findChild(again, "repertoireSections"), "contentY", 900)
        compare(createTemporaryObject(screenMaker, test, { mode: "composers", visit: "two" }).tab, 0, "a new visit starts at the first tab")
    }

    function test_a_route_to_a_tab_opens_it() {
        compare(createTemporaryObject(screenMaker, test, { mode: "periods" }).tab, 1)
        compare(createTemporaryObject(screenMaker, test, { mode: "instruments" }).tab, 1)
        verify(!findChild(createTemporaryObject(screenMaker, test, { mode: "conductors" }), "discoveryTabs").visible, "a list of its own now")
    }

    function test_a_failure_is_said_once_and_can_be_tried_again() {
        const page = createTemporaryObject(screenMaker, test, { mode: "periods" })
        tryVerify(() => findChild(page, "repertoireModel"))
        findChild(page, "repertoireModel").answer({ sections: [], error: "the library is busy" })
        compare(page.failure, "the library is busy")
        verify(!findChild(page, "discoveryContent").visible)
        page.retry()
        compare(findChild(page, "repertoireModel").asked.length, 2)
    }

    function test_the_tabs_fit_or_are_dragged_in_every_language_data() {
        return ["en", "de", "es", "fr", "ja", "nl", "pt", "ru", "zh_TW"].map(code => ({ tag: code, code: code }))
    }
    function test_the_tabs_fit_or_are_dragged_in_every_language(data) {
        I18n.choose(data.code)
        for (const mode of ["composers", "compositions"]) {
            const page = createTemporaryObject(screenMaker, test, { mode: mode, width: 560 })
            const strip = findChild(page, "discoveryTabStrip"), tabs = findChild(page, "discoveryTabs")
            const last = tabs.options.length - 1
            page.changeTab(last)
            waitForRendering(page)
            verify(strip.mapToItem(page, strip.width, 0).x <= page.width)
            tryVerify(() => tabs.mapToItem(strip, tabs.width, 0).x <= strip.width + 1, 1000, "the open tab is in sight")
        }
    }
}
