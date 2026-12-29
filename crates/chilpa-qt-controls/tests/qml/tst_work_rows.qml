import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A work in a list of tracks: its length and its buttons are always there,
// the pointer over them stays the list's, and a line says where it ends.
TestCase {
    id: test
    name: "WorkRows"
    when: windowShown
    visible: true
    width: 900; height: 400

    TrackListModel { id: tracks }
    TrackList { id: list; width: 880; height: 380; model: tracks; rich: false }
    readonly property Item view: findChild(list, "trackListView")

    function entry(kind, name, meta, depth) {
        return { trackId: kind ? 0 : tracks.count + 1, rowKind: kind, number: 1, title: name, artist: "Artist", album: "Album", sourceName: "", sourceInfo: "{}", composer: "",
            duration: "3:00", plays: 0, quality: "", tier: 0, available: true, playing: false, selected: false, headerLabel: kind ? name : "", headerMeta: meta || "",
            headerWork: meta !== undefined, headerDepth: depth || 0, headerComposer: "", headerComposerTarget: "", art: "", explicitContent: false, aiGenerated: false, group: "", credits: "" }
    }
    function init() {
        failOnWarning(/ReferenceError|TypeError|Binding loop/)
        Motion.reduced = true
        tracks.clear()
        for (const row of [entry(1, "A very long name of a work ".repeat(10), "1:12:40"), entry(1, "Act I", "6:00", 1), entry(0, "One"), entry(0, "Two"), entry(3, ""), entry(0, "Song")]) tracks.append(row)
        view.forceLayout()
        mouseMove(test, test.width - 1, test.height - 1)
        waitForRendering(list)
    }
    function cleanup() { Motion.reduced = false; TipState.hide(TipState.target) }
    function button(row, at) {
        const area = view.itemAtIndex(row).groupActionArea
        return area.mapToItem(test, at * (Metrics.button24 + Metrics.gap4) + Metrics.button24 / 2, area.height / 2)
    }

    function test_the_length_and_the_buttons_are_there_without_the_pointer() {
        for (const [row, said] of [[0, "1:12:40"], [1, "6:00"]]) {
            const item = view.itemAtIndex(row), length = findChild(item, "workLength"), title = findChild(item, "workHeaderTitle"), area = item.groupActionArea
            verify(length.visible && area.visible)
            compare(length.text, said)
            compare(area.children.filter(child => child.modelData !== undefined).length, 2)
            verify(title.mapToItem(item, title.width, 0).x < length.mapToItem(item, 0, 0).x, "the title ends before the length")
            verify(length.mapToItem(item, length.width, 0).x < area.mapToItem(item, 0, 0).x, "which is before the buttons")
            const top = area.mapToItem(item, 0, 0).y
            verify(top >= 0 && top + area.height <= item.height, "the buttons stay in the row: " + top)
        }
        const ends = [0, 1].map(row => button(row, 1).x)
        compare(ends[0], ends[1], "one column")
    }

    function test_the_pointer_over_a_button_stays_on_its_row_and_the_click_arrives() {
        for (const [at, action] of [[0, 1], [1, 3]]) {
            const place = button(0, at)
            for (let step = -8; step <= 8; ++step) {
                mouseMove(test, place.x + step, place.y)
                wait(0)
                compare(view.hovered, 0); compare(view.actionHovered, action)
            }
        }
        const play = button(0, 0)
        tracks.lastAction = ""; tracks.lastRow = -1
        mouseClick(test, play.x, play.y)
        compare(tracks.lastAction, "play"); compare(tracks.lastRow, 0)
        const queue = button(1, 1)
        mouseClick(test, queue.x, queue.y)
        const menu = Array.from(list.children).concat(Array.from(list.resources)).find(item => item.groupRow !== undefined)
        verify(menu, "the queue's menu")
        compare(menu.groupRow, 1)
    }

    function test_a_line_ends_the_work_and_takes_no_click() {
        const row = view.itemAtIndex(4), line = findChild(row, "workEnd")
        compare(row.height, Metrics.rowRule)
        verify(line.visible && line.width > row.width / 2)
        verify(!row.groupActionArea || !row.groupActionArea.visible)
        const place = row.mapToItem(test, row.width / 2, row.height / 2), before = list.cursorRow
        mouseClick(test, place.x, place.y)
        compare(list.cursorRow, before)
        verify(findChild(view.itemAtIndex(0), "workEnd").visible === false)
    }
}
