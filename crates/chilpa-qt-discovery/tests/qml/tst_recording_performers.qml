import QtQuick
import QtTest
import app.chilpa
import "../../qml/Patterns"

// A recording's performers share one line; when it is cut short the whole
// list opens in a popup, each name a way to that artist.
TestCase {
    id: test
    name: "RecordingPerformers"
    when: windowShown
    visible: true
    width: 900
    height: 520
    property var opened: []
    readonly property var soloists: Array.from({length: 15}, (_, n) => "Soloist number " + (n + 1))
    Component {
        id: maker
        DiscoveryWorkTable {
            width: 900; height: 400
            recordings: true
            entries: [
                {kind:"recording", name:"Oratorio", artist:test.soloists.join(", "), performers:test.soloists, recording:"a", tracks:12, duration:3000000, album:1},
                {kind:"recording", name:"Sonata", artist:"Pianist", performers:["Pianist"], recording:"b", tracks:3, duration:600000, album:2}
            ]
            onActivated: entry => test.opened.push(entry)
        }
    }
    function init() { opened = [] }
    function cell(table, index) {
        const rows = findChild(table, "discoveryEntries")
        tryVerify(() => !!rows.itemAtIndex(index))
        return findChild(rows.itemAtIndex(index), "discoveryWorkCell:credit")
    }
    function tipOf(credit) { return findChild(credit, "cutNamesTip") }

    function test_a_long_list_is_cut_with_an_ellipsis_and_a_short_one_is_not() {
        const table = createTemporaryObject(maker, this)
        const long = cell(table, 0)
        compare(long.elide, Text.ElideRight)
        verify(long.truncated)
        verify(!cell(table, 1).truncated)
    }

    function test_clicking_the_cut_line_lists_every_performer_without_opening_the_row() {
        const table = createTemporaryObject(maker, this)
        const credit = cell(table, 0)
        mouseClick(credit)
        const tip = tipOf(credit)
        tryCompare(tip, "opened", true)
        const list = findChild(tip.contentItem, "nameTipList")
        compare(list.count, 15)
        verify(findChild(list, "nameTipEntry:Soloist number 1"))
        compare(opened.length, 0)
    }

    function test_hovering_the_cut_line_opens_the_list() {
        const table = createTemporaryObject(maker, this)
        const credit = cell(table, 0)
        mouseMove(credit, 20, credit.height / 2)
        tryCompare(tipOf(credit), "opened", true, 3000)
    }

    function test_a_whole_line_opens_its_row_and_no_list() {
        const table = createTemporaryObject(maker, this)
        const credit = cell(table, 1)
        mouseClick(credit)
        compare(opened.length, 1)
        compare(opened[0].kind, "recording")
        verify(!tipOf(credit).opened)
    }

    function test_choosing_a_name_opens_that_artist_and_closes_the_list() {
        const table = createTemporaryObject(maker, this)
        const credit = cell(table, 0)
        mouseClick(credit)
        const tip = tipOf(credit)
        tryCompare(tip, "opened", true)
        mouseClick(findChild(tip.contentItem, "nameTipEntry:Soloist number 2"))
        compare(opened.length, 1)
        compare(opened[0].kind, "performer")
        compare(opened[0].name, "Soloist number 2")
        tryCompare(tip, "opened", false)
    }

    function test_the_close_button_escape_and_a_click_outside_close_it() {
        const table = createTemporaryObject(maker, this)
        const credit = cell(table, 0)
        const tip = tipOf(credit)
        mouseClick(credit)
        tryCompare(tip, "opened", true)
        mouseClick(findChild(tip.contentItem, "nameTipClose"))
        tryCompare(tip, "opened", false)
        mouseClick(credit)
        tryCompare(tip, "opened", true)
        keyClick(Qt.Key_Escape)
        tryCompare(tip, "opened", false)
        mouseClick(credit)
        tryCompare(tip, "opened", true)
        mouseClick(table, 5, table.height - 5)
        tryCompare(tip, "opened", false)
        compare(opened.length, 0)
    }
}
