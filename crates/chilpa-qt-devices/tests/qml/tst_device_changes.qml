import QtQuick
import QtTest
import app.chilpa.devices
import app.chilpa.kit
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

TestCase {
    id: test
    name: "DeviceChanges"
    when: windowShown
    visible: true
    width: 1280
    height: 900
    Component { id: spyComponent; SignalSpy {} }
    Component { id: tableComponent; DeviceChanges { width: 1100; height: 400 } }
    readonly property var changes: [
        { path: "Music/a.flac", action: "Copy", title: "Blue Train", artist: "John Coltrane", album: "Blue Train", size: "96 MiB", kind: "media", reason: "selected", reason_label: "", origin: "this", origin_label: "This Chilpa", approval: "", storage: false, playlist: false },
        { path: "Music/b/cover.jpg", action: "Copy", title: "cover.jpg", artist: "Bill Evans Trio", album: "Sunday at the Village Vanguard", size: "412 KiB", kind: "cover", reason: "selected", reason_label: "", origin: "this", origin_label: "This Chilpa", approval: "", storage: false, playlist: false },
        { path: "Music/c.flac", action: "Remove", title: "Part I", artist: "Keith Jarrett", album: "The Köln Concert", size: "402 MiB", kind: "media", reason: "duplicate", reason_label: "Duplicate", origin: "other", origin_label: "Other Chilpa · mini", approval: "other", storage: false, playlist: false },
        { path: "Old/fratres.mp3", action: "Remove", title: "Fratres", artist: "Arvo Pärt", album: "Tabula Rasa", size: "118 MiB", kind: "media", reason: "staged", reason_label: "Chosen in Device", origin: "foreign", origin_label: "Not from Chilpa", approval: "foreign", storage: true, playlist: false }
    ]
    function init() {
        ThemeModel.palette = {"surface.window":"#1b1e20","surface.panel":"#232629","text.primary":"#fcfcfc","text.secondary":"#a1a9b1","text.tertiary":"#6e767e","stroke.hairline":"#34373a","fill.field":"#2b2e30","state.selected":"#34373a","state.stripe":"#212426","row.selected":"#3d2225","accent":"#d8323a","text.onAccent":"#ffffff","status.negative":"#e5606d","status.positive":"#27ae60","overlay.button":"#202020","overlay.ink":"#f0f0f0"}
        ThemeModel.rev++
        DeviceSync.lastAction = []
    }
    function make(component, properties) { const item = createTemporaryObject(component, test, properties || {}); verify(item); return item }
    function spy(target, signalName) { return createTemporaryObject(spyComponent, test, { target: target, signalName: signalName }) }
    function rowAt(list, index) { tryVerify(() => list.itemAtIndex(index) !== null); return list.itemAtIndex(index) }

    function test_each_change_is_one_line_with_its_origin_and_removals_stand_out() {
        const table = make(tableComponent, { rows: test.changes, pages: 2 })
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 4)
        const removal = rowAt(list, 3)
        compare(findChild(removal, "deviceChangeAction").text, "Remove · Chosen in Device")
        verify(Qt.colorEqual(findChild(removal, "deviceChangeAction").color, Theme.color.statusNegative))
        compare(findChild(removal, "deviceChangeOrigin").text, "Not from Chilpa")
        verify(!Qt.colorEqual(findChild(rowAt(list, 0), "deviceChangeAction").color, Theme.color.statusNegative))
        compare(findChild(rowAt(list, 0), "deviceChangeBy").text, "John Coltrane · Blue Train")
        compare(rowAt(list, 0).height, DeviceLayout.lineHeight)
        const paged = spy(table, "pageAsked")
        mouseClick(findChild(table, "deviceNextPage"))
        compare(paged.signalArguments[0][0], 1)
        table.narrow = true
        verify(!findChild(rowAt(list, 3), "deviceChangeOrigin").visible)
        compare(findChild(rowAt(list, 3), "deviceChangeBy").text, "Arvo Pärt · Tabula Rasa · Not from Chilpa", "a narrow window folds the origin into the music")
        table.rows = []
        tryCompare(list, "count", 0)
    }

    function test_empty_partial_and_huge_values_stay_inside_the_line() {
        const long = "A very long title that goes on and on ".repeat(20)
        const rows = [
            { path: "x/1", action: "Copy", title: long, artist: long, album: long, size: "9999999999999 GiB", origin_label: long, approval: "", reason_label: long },
            { path: "x/2" }
        ]
        const table = make(tableComponent, { rows: rows, width: 360, narrow: true })
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 2)
        for (let i = 0; i < 2; ++i) {
            const line = rowAt(list, i)
            compare(line.height, DeviceLayout.lineHeight)
            const action = findChild(line, "deviceChangeAction")
            verify(action.x >= 0 && action.x + action.width <= line.width)
            const by = findChild(line, "deviceChangeBy")
            verify(by.width >= 0 && by.mapToItem(line, by.width, 0).x <= line.width)
        }
        compare(findChild(rowAt(list, 1), "deviceChangeAction").text, "")
        verify(table.musicWidth >= 0)
        table.width = 40
        verify(table.musicWidth >= 0 && table.actionWidth >= 0 && table.originWidth >= 0)
    }

    function test_a_row_reads_as_one_sentence_to_a_screen_reader() {
        const table = make(tableComponent, { rows: test.changes })
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 4)
        compare(rowAt(list, 3).Accessible.role, Accessible.ListItem)
        compare(rowAt(list, 3).Accessible.name, "Remove · Chosen in Device, Fratres, Arvo Pärt · Tabula Rasa, Not from Chilpa, 118 MiB")
    }

    function test_the_pager_hides_on_one_page() {
        const table = make(tableComponent)
        verify(!findChild(table, "deviceNextPage").visible)
    }
}
