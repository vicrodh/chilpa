import QtQuick
import QtQuick.Controls.Basic
import QtTest
import app.chilpa
import app.chilpa.controls
import "../../qml/Patterns"
import "../../qml/Components"
import "../../../chilpa-qt/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as Kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

TestCase {
    id: test
    name: "ViNavigation"
    when: windowShown
    visible: true
    width: 1000
    height: 600
    WindowControls { id: controls; window: test.Window.window }
    TrackListModel { id: tracks }
    TrackList { id: list; width: 1000; height: 400; model: tracks; rich: false }
    Kit.ScrollMemory { id: memory; viewport: list.rows; key: "" }
    TextInput { id: input; y: 430; width: 300; height: 30 }
    Item { id: searchHost; property bool compact: false }
    QtObject { id: query; property string text: ""; property string source: "" }
    Popup {
        id: results
        property bool ownInput: false
        property int current: 0
        property int confirms: 0
        function step(by) { current += by }
        function chooseCurrent() { ++confirms; close() }
        focus: false
    }
    SearchCommands { host: searchHost; search: query; field: input; flyout: results }
    function event(action, count) {
        Hotkeys.answer = action
        Hotkeys.repeat = count || 1
        controls.pressed({ key: Qt.Key_J, modifiers: 0, text: "j", accepted: false })
    }
    function init() {
        memory.key = ""
        Hotkeys.snapshot = JSON.stringify({ keymap: "vi" })
        Hotkeys.searchActive = false
        Hotkeys.repeat = 1
        Hotkeys.answer = ""
        controls.immersiveOpen = false
        results.close()
        results.current = 0
        results.confirms = 0
        input.text = ""
        tracks.clear()
        for (let i = 0; i < 30; ++i) tracks.append(row(i))
        list.rows.forceLayout()
        list.cursorRow = -1
        list.forceActiveFocus()
    }
    function row(i) { return {trackId:i+1, rowKind: i === 3 ? 1 : 0, number:i+1, title:"Track " + i, artist:"Artist", album:"Album", sourceName:"", duration:"3:00", plays:0, quality:"FLAC", tier:2, available:true, playing:false, selected:false, headerLabel:i===3?"Header":"", headerMeta:"", art:""} }
    function cleanup() { results.close(); Hotkeys.answer = ""; Hotkeys.searchActive = false }
    function test_cursor_skips_headers_and_runs_real_row_methods() {
        event("list.first")
        compare(list.cursorRow, 0)
        event("list.down", 5)
        compare(list.cursorRow, 6)
        event("list.last")
        compare(list.cursorRow, 29)
        event("list.halfUp")
        verify(list.cursorRow < 29)
        event("list.queue")
        compare(tracks.lastAction, "queue")
        compare(tracks.lastRow, list.cursorRow)
        event("list.favorite")
        compare(tracks.lastAction, "favorite")
        event("list.play")
        compare(tracks.lastAction, "play")
    }
    function test_text_fields_and_immersive_views_keep_background_lists_idle() {
        event("list.first")
        input.forceActiveFocus()
        keyClick("j")
        compare(input.text, "j")
        compare(list.cursorRow, 0)
        controls.pressed({key:Qt.Key_Escape, modifiers:0, text:"", accepted:false})
        verify(list.activeFocus)
        controls.immersiveOpen = true
        event("list.down")
        compare(list.cursorRow, 0)
        event("list.play")
        verify(tracks.lastAction !== "play")
    }
    function test_search_enter_confirms_the_result_above_the_background_list() {
        Hotkeys.searchCommand("Album", "local")
        compare(query.text, "Album")
        compare(query.source, "local")
        verify(Hotkeys.searchActive)
        event("search.next")
        compare(results.current, 1)
        const previous = tracks.lastAction
        event("list.play")
        compare(results.confirms, 1)
        compare(tracks.lastAction, previous)
        verify(!Hotkeys.searchActive)
    }
    // Right after Back returned the list to its place, the page's own moves stand: the vi
    // cursor's keys, the letter strip's jump, the listen list's top and playing row, and
    // an offset set outright after saying so, as the artist page's section bar sets it. So do the
    // top as a row comes and the end as one goes.
    function test_a_move_the_page_makes_inside_the_window_stands_data() {
        return [{tag: "first key", move: () => event("list.first")}, {tag: "last key", move: () => event("list.last")},
            {tag: "letter jump", move: () => list.jumpTo(20)}, {tag: "to the top", move: () => list.positionAt(0, ListView.Beginning)},
            {tag: "playing row", move: () => list.positionAt(25, ListView.Center)},
            {tag: "section bar", move: () => { KitPrimitives.Visit.moved(list.rows); list.rows.contentY = list.rows.originY + 120 }},
            {tag: "to the top as a row comes", move: () => { tracks.append(row(30)); list.positionAt(0, ListView.Beginning) }},
            {tag: "the end as a row goes", move: () => { tracks.remove(29); event("list.last") }}]
    }
    function test_a_move_the_page_makes_inside_the_window_stands(data) {
        const view = list.rows, offset = () => view.contentY - view.originY + view.topMargin
        KitPrimitives.Visit.keep("vi-place-" + data.tag, 300)
        memory.key = "vi-place-" + data.tag
        tryVerify(() => Math.abs(offset() - 300) < 1, 2000, "the place is reached: " + offset())
        wait(20)
        data.move()
        const moved = view.contentY
        verify(Math.abs(offset() - 300) > 1, "the move goes elsewhere: " + offset())
        wait(200)
        compare(view.contentY, moved, "the page's own move stands")
        verify(!memory.armed, "and the place is the page's again")
    }
    // A place past the end is held for its rows; the letter strip's jump meanwhile is the page's,
    // and the rows that come after it leave the view where the jump put it.
    function test_a_jump_while_the_place_waits_stands() {
        const view = list.rows, offset = () => view.contentY - view.originY + view.topMargin
        KitPrimitives.Visit.keep("vi-waiting", 5000)
        memory.key = "vi-waiting"
        verify(memory.armed && memory.wanted === 5000, "the place is held for its rows")
        list.jumpTo(10)
        const jumped = offset()
        verify(jumped > 0, "the jump goes down: " + jumped)
        for (let i = 30; i < 300; ++i) tracks.append(row(i))
        wait(200)
        compare(offset(), jumped, "the jump stands")
        verify(!memory.armed)
    }
}
