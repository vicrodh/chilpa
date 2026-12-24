import QtQuick
import QtTest
import QtQuick.Window
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// Periods and Instruments: what each shows, where each thing leads, and
// that a page is read once and says why when there is nothing.
TestCase {
    id: test
    name: "Repertoire"
    when: windowShown
    visible: true
    width: 1100
    height: 700

    Component { id: periodsOf; Item { property string routeKey: ""; property alias page: page; width: 1100; height: 700; PeriodsScreen { id: page; anchors.fill: parent } } }
    Component { id: instrumentsOf; Item { property string routeKey: ""; property alias page: page; width: 1100; height: 700; InstrumentsScreen { id: page; anchors.fill: parent } } }

    function composers(count) { return Array.from({ length: count }, (_, at) => ({ name: "Composer " + (at + 1), years: "1700–1750", albums: 1, portrait: "" })) }
    function works(count) { return Array.from({ length: count }, (_, at) => ({ name: "Suite No. " + (at + 1), work: "suite:" + (at + 1), composers: ["Someone"] })) }
    function period(id, name, count, total) { return { id: id, name: name, years: "1600–1750", total: total || count, composers: composers(count) } }
    function init() { Navigation.went = [] }

    function test_periods_stand_in_order_with_their_years_and_composers() {
        const page = createTemporaryObject(periodsOf, test).page
        compare(page.pageModel.asked, ["periods:"])
        verify(findChild(page, "repertoireLoading").visible)
        page.pageModel.answer({ sections: [period("romantic", "Romantic", 5), period("baroque", "Baroque", 12, 30)] })
        verify(!findChild(page, "repertoireLoading").visible)
        const romantic = findChild(page, "section:romantic"), baroque = findChild(page, "section:baroque")
        verify(romantic.y < baroque.y)
        compare(romantic.columns, 4)
        compare(findChild(romantic, "periodHeading").title, "Romantic")
        compare(findChild(romantic, "periodHeading").link, "", "all of them are there")
        compare(findChild(baroque, "periodHeading").link, "Explore")
        compare(baroque.y, romantic.height, "the line of time has no gap")
        const portrait = findChild(romantic, "periodPortrait")
        compare(portrait.radius, portrait.width / 2)
        findChild(baroque, "periodHeading").linkClicked()
        compare(Navigation.went, ["periods", "baroque"])
        mouseClick(findChild(romantic, "composer:Composer 2"))
        compare(Navigation.went, ["composers", JSON.stringify({ kind: "composer", name: "Composer 2" })])
    }

    function test_a_period_opened_whole_has_every_composer() {
        const page = createTemporaryObject(periodsOf, test, { routeKey: "baroque" }).page
        compare(page.pageModel.asked, ["periods:baroque"])
        page.pageModel.answer({ sections: [{ id: "baroque", name: "Baroque", years: "1600–1750", total: 30, composers: [] }] }, composers(30))
        const grid = findChild(page, "repertoireRows")
        compare(page.scrollView, grid)
        compare(grid.count, 30)
        const head = findChild(grid, "repertoireHead")
        compare([head.title, head.count], ["Baroque", "1600–1750 · 30 composers"])
        tryVerify(() => findChild(grid, "composer:Composer 1"))
        verify(!findChild(grid, "composer:Composer 30") || grid.contentHeight < grid.height * 2, "only what is near is built")
    }

    function test_a_work_plays_from_its_button_and_opens_from_its_line() {
        const page = createTemporaryObject(instrumentsOf, test).page
        compare(page.pageModel.asked, ["instruments:"])
        page.pageModel.answer({ sections: [{ id: "cello", name: "Cello", total: 9, works: works(6) }] })
        const cello = findChild(page, "section:cello"), row = findChild(cello, "work:Suite No. 1")
        compare(cello.columns, 2)
        compare(row.line, "Someone • Suite No. 1")
        const key = { kind: "work", name: "Suite No. 1", work: "suite:1", composers: ["Someone"] }
        mouseClick(findChild(row, "playWork"))
        compare(page.pageModel.played, [key])
        compare(Navigation.went, [])
        mouseClick(findChild(row, "openWork"))
        compare(Navigation.went, ["compositions", JSON.stringify(key)])
        findChild(cello, "instrumentHeading").linkClicked()
        compare(Navigation.went, ["instruments", "cello"])
    }

    function test_a_long_line_takes_two_lines_and_no_more() {
        const page = createTemporaryObject(instrumentsOf, test).page
        const long = Object.assign(works(1)[0], { name: "Sonata for Violin and Piano ".repeat(12) })
        page.pageModel.answer({ sections: [{ id: "violin", name: "Violin", total: 1, works: [long] }] })
        const line = findChild(findChild(page, "section:violin"), "openWork").contentItem
        tryCompare(line, "lineCount", 2)
        verify(line.truncated)
        verify(line.implicitHeight <= Metrics.rowRich)
    }

    function test_a_section_far_below_is_built_when_it_comes_near() {
        const page = createTemporaryObject(instrumentsOf, test).page
        page.pageModel.answer({ sections: Array.from({ length: 20 }, (_, at) => ({ id: "i" + at, name: "I" + at, total: 6, works: works(6) })) })
        const last = findChild(page, "section:i19"), list = page.scrollView
        verify(!last.built)
        const height = list.contentHeight
        list.contentY = height - list.height
        tryVerify(() => last.built)
        compare(list.contentHeight, height, "building it moves nothing")
    }

    function test_nothing_classical_says_so_and_a_failure_can_be_tried_again() {
        const page = createTemporaryObject(periodsOf, test).page
        page.pageModel.answer({ sections: [] })
        verify(findChild(page, "repertoireMessage").visible)
        compare(findChild(page, "repertoireMessageTitle").text, "No composers with a known period")
        verify(!findChild(page, "repertoireRetry").visible)
        page.pageModel.answer({ sections: [], error: "the library is busy" })
        compare(findChild(page, "repertoireMessageTitle").text, "Could not read the library")
        waitForPolish(test.Window.window)
        mouseClick(findChild(page, "repertoireRetry"))
        compare(page.pageModel.asked.length, 2)
    }

    function test_a_narrow_page_uses_fewer_columns() {
        const host = createTemporaryObject(periodsOf, test, { width: 520 })
        host.page.pageModel.answer({ sections: [period("baroque", "Baroque", 5)] })
        const section = findChild(host.page, "section:baroque")
        compare(section.columns, 2)
        for (let at = 1; at <= 5; at++) {
            const cell = findChild(section, "composer:Composer " + at)
            verify(cell.mapToItem(host, cell.width, 0).x <= host.width)
        }
    }
}
