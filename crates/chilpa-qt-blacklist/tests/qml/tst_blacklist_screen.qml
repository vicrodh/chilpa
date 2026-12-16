import QtQuick
import QtTest
import app.chilpa
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// The blacklist's manager: it reads on arrival and shows reading, an empty
// tab, a search with nothing, then the rows; the tabs and the search go to
// the bridge and are there again when the page comes back; the switch says
// its state and the notice shows while it is off; Clear All shows only
// with something to clear and asks first; a row taken off leaves at once
// and comes back if the blacklist kept it.
TestCase {
    id: test
    name: "BlacklistScreen"
    when: windowShown
    visible: true
    width: 1200
    height: 800

    Component { id: screenOf; BlacklistScreen { width: 1200; height: 800 } }

    readonly property var artist: ({ key: "Artist A", name: "Artist A", added_at: 1765756800, origin: "local artist:Artist A" })
    readonly property var genre: ({ key: "genre:jazz", name: "Jazz", added_at: 1765756800, subgenres: 4 })

    function documentOf(tab, count, rows, enabled) {
        const out = { tab: tab, enabled: enabled !== false, query: Blacklist.query,
            artists: { count: 0, rows: [] }, albums: { count: 0, rows: [] }, genres: { count: 0, rows: [] } }
        out[["artists", "albums", "genres"][tab]] = { count: count, rows: rows }
        return JSON.stringify(out)
    }
    function shown(page) {
        return ["blacklistLoading", "blacklistEmpty", "blacklistNoResults", "blacklistRows"].filter(name => findChild(page, name).visible)
    }

    function init() {
        Blacklist.asked = []
        Blacklist.document = ""
        Blacklist.tab = 0
        Blacklist.query = ""
        Navigation.went = []
    }

    function test_the_body_reads_then_shows_empty_no_results_and_rows() {
        const page = createTemporaryObject(screenOf, test)
        verify(Blacklist.asked.indexOf("reload") >= 0, "the page reads when it arrives")
        compare(shown(page), ["blacklistLoading"])
        Blacklist.document = documentOf(0, 0, [])
        compare(shown(page), ["blacklistEmpty"])
        compare(findChild(findChild(page, "blacklistEmpty"), "blacklistEmptyTitle").text, "No blacklisted artists")
        Blacklist.query = "zz"
        Blacklist.document = documentOf(0, 1, [])
        compare(shown(page), ["blacklistNoResults"])
        compare(findChild(findChild(page, "blacklistNoResults"), "blacklistEmptyTitle").text, "No results for \"zz\"")
        Blacklist.document = documentOf(0, 1, [test.artist])
        compare(shown(page), ["blacklistRows"])
        tryVerify(() => findChild(page, "blacklistRowName") !== null)
        compare(findChild(page, "blacklistRowName").text, "Artist A")
    }

    function test_a_tab_reads_again_and_says_its_own_empty() {
        const page = createTemporaryObject(screenOf, test)
        findChild(page, "blacklistTabs").activated(2)
        verify(Blacklist.asked.indexOf("tab:2") >= 0)
        compare(shown(page), ["blacklistLoading"], "an artists' document is not the genres'")
        Blacklist.document = documentOf(2, 0, [])
        compare(findChild(findChild(page, "blacklistEmpty"), "blacklistEmptyTitle").text, "No blocked genres")
    }

    function test_the_search_goes_to_the_bridge_and_a_page_that_comes_back_keeps_both() {
        let page = createTemporaryObject(screenOf, test)
        findChild(page, "blacklistSearch").text = "reg"
        verify(Blacklist.asked.indexOf("search:reg") >= 0)
        findChild(page, "blacklistTabs").activated(1)
        page.destroy()
        Blacklist.asked = []
        page = createTemporaryObject(screenOf, test)
        compare(findChild(page, "blacklistTabs").current, 1)
        compare(findChild(page, "blacklistSearch").text, "reg")
        compare(Blacklist.asked.filter(what => what.startsWith("search:")).length, 0, "showing the search again does not search again")
    }

    function test_the_switch_says_its_state_and_the_notice_shows_while_off() {
        const page = createTemporaryObject(screenOf, test)
        Blacklist.document = documentOf(0, 1, [test.artist], true)
        const chip = findChild(page, "blacklistSwitch")
        compare(chip.text, "Enabled")
        verify(!findChild(page, "blacklistNotice").visible)
        mouseClick(chip)
        verify(Blacklist.asked.indexOf("enabled:false") >= 0)
        Blacklist.document = documentOf(0, 1, [test.artist], false)
        compare(chip.text, "Disabled")
        verify(findChild(page, "blacklistNotice").visible)
        mouseClick(chip)
        verify(Blacklist.asked.indexOf("enabled:true") >= 0)
    }

    function test_clear_all_shows_only_with_something_to_clear_and_asks_first() {
        Blacklist.tab = 2
        const page = createTemporaryObject(screenOf, test)
        Blacklist.document = documentOf(2, 0, [])
        const clear = findChild(page, "blacklistClear")
        verify(!clear.visible, "genres with nothing hidden have nothing to clear")
        Blacklist.document = documentOf(2, 1, [test.genre])
        verify(clear.visible)
        tryVerify(() => clear.x > 0, 1000, "the row places the chip before it is clicked")
        compare(findChild(page, "blacklistCount").text, "1 genre")
        mouseClick(clear)
        const confirm = findChild(page, "blacklistClearConfirmation")
        tryVerify(() => confirm.opened)
        compare(confirm.message, "This will remove all 1 blocked genres. This cannot be undone.")
        compare(Blacklist.asked.indexOf("clear:2"), -1, "nothing goes before it is confirmed")
        confirm.confirmed()
        verify(Blacklist.asked.indexOf("clear:2") >= 0)
        confirm.close()
    }

    function test_a_row_taken_off_leaves_at_once_and_comes_back_if_kept() {
        const page = createTemporaryObject(screenOf, test)
        Blacklist.document = documentOf(0, 1, [test.artist])
        tryVerify(() => findChild(page, "blacklistRowRemove") !== null)
        const row = findChild(page, "blacklistRowRemove").parent
        mouseClick(findChild(page, "blacklistRowRemove"))
        verify(Blacklist.asked.indexOf("remove:artist:Artist A") >= 0)
        verify(!row.visible, "the row leaves before the answer")
        Blacklist.changed("artist:Artist A", true)
        verify(row.visible, "the blacklist kept it, so it comes back")
    }

    function test_a_row_taken_off_comes_back_when_the_same_rows_arrive_again() {
        const page = createTemporaryObject(screenOf, test)
        Blacklist.document = documentOf(0, 1, [test.artist])
        tryVerify(() => findChild(page, "blacklistRowRemove") !== null)
        const row = findChild(page, "blacklistRowRemove").parent
        mouseClick(findChild(page, "blacklistRowRemove"))
        verify(!row.visible, "the row leaves before the answer")
        Blacklist.arrived()
        verify(row.visible, "a change the list refused reads back the same rows, and the row returns")
    }

    function test_the_rows_are_read_again_when_the_library_moves_or_the_page_is_shown_again() {
        const page = createTemporaryObject(screenOf, test)
        const reads = () => Blacklist.asked.filter(what => what === "reload").length
        const first = reads()
        Library.contentRev++
        compare(reads(), first + 1, "a landed rewrite or a library change reads the document again")
        page.visible = false
        compare(reads(), first + 1, "a page that is hidden reads nothing")
        Library.contentRev++
        compare(reads(), first + 1, "a page out of sight reads nothing when the library moves")
        page.visible = true
        compare(reads(), first + 2, "a page shown again reads again, whether or not the revision moved")
    }

    function test_the_rows_show_while_the_switch_is_off() {
        const page = createTemporaryObject(screenOf, test)
        Blacklist.document = documentOf(0, 0, [], false)
        compare(shown(page), ["blacklistEmpty"])
        verify(findChild(page, "blacklistNotice").visible)
        Blacklist.document = documentOf(0, 1, [test.artist], false)
        compare(shown(page), ["blacklistRows"])
        tryVerify(() => findChild(page, "blacklistRowName") !== null)
        compare(findChild(page, "blacklistRowName").text, "Artist A")
    }

    function test_a_row_opens_where_it_lives() {
        const page = createTemporaryObject(screenOf, test)
        Blacklist.targets = ({ "artist:Artist A": { route: "artist", name: "Artist A" } })
        Blacklist.document = documentOf(0, 1, [test.artist])
        tryVerify(() => findChild(page, "blacklistRowBody") !== null)
        mouseClick(findChild(page, "blacklistRowBody"))
        compare(Navigation.went, ["artist", "Artist A"])
        Blacklist.targets = ({})
    }
}
