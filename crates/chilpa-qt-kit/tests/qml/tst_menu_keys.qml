import QtQuick
import QtQuick.Window
import QtTest
import "../../qml/Primitives"
import "../../qml/Components"

// A menu without a search answers the keyboard by itself: whoever opened
// it gave the keyboard up to it.
TestCase {
    id: test
    name: "MenuKeys"
    when: windowShown
    visible: true
    width: 700
    height: 600

    property int behind: 0

    Modal {
        id: dialog
        preferredWidth: 400
        preferredHeight: 300
        // What a dialog does with an Enter nothing inside it took.
        Item {
            width: 300
            height: 200
            Keys.onReturnPressed: test.behind++
            Keys.onSpacePressed: test.behind++
            SelectField {
                id: inside
                width: 200
                options: ["One", "Two", "Three"]
                values: ["1", "2", "3"]
                value: "1"
                onPicked: (next) => value = next
            }
        }
    }
    SelectField {
        id: select
        width: 200
        values: ["1", "2", "3", "4"]
        options: ["One", "Two", "Three", "Four"]
        value: "2"
        onPicked: (next) => value = next
    }
    SortButton {
        id: sort
        y: 50
        value: "artist"
        options: [{ value: "artist", text: "Artist" }, { value: "year", text: "Year" }, { value: "title", text: "Title" }]
        onPicked: (next) => value = next
    }
    StatusField { id: status; y: 100; state: "Ready"; options: ["Restart", "Remove"]; values: ["restart", "remove"] }
    PillButton {
        id: opener
        y: 150; text: "Go"
        onClicked: actions.open()
        Menu {
            id: actions
            entries: [{ text: "A heading", note: true }, { text: "Play" }, { separator: true }, { text: "Unavailable", enabled: false }, { text: "Remove" }]
            footerEntries: [{ text: "Details" }]
        }
    }
    PillButton {
        id: tallOpener
        y: 200; text: "Go"
        onClicked: tall.open()
        Menu { id: tall; heightLimit: 120; entries: Array.from({ length: 30 }, (_, i) => ({ text: "Line " + i, keepOpen: true })) }
    }
    PillButton {
        id: pairOpener
        y: 250; text: "Go"
        onClicked: pair.open()
        MenuCascade { id: pair; entries: [{ text: "Play", act: "play" }, { text: "Queues", submenu: true, children: [{ text: "New", act: "new" }, { text: "Jazz", act: "jazz" }] }] }
    }

    SignalSpy { id: picked; target: select; signalName: "picked" }
    SignalSpy { id: insidePicked; target: inside; signalName: "picked" }
    SignalSpy { id: statusPicked; target: status; signalName: "picked" }
    SignalSpy { id: chosen; target: actions; signalName: "chosen" }
    SignalSpy { id: footerChosen; target: actions; signalName: "footerChosen" }
    SignalSpy { id: tallChosen; target: tall; signalName: "chosen" }
    SignalSpy { id: pairChosen; target: pair; signalName: "actionChosen" }

    function cleanup() {
        for (const surface of [findChild(select, "selectOptions"), findChild(inside, "selectOptions"), findChild(sort, "sortMenu"), actions, tall, pair, dialog]) {
            if (!surface)
                continue
            surface.close()
            tryCompare(surface, "visible", false)
        }
        for (const spy of [picked, insidePicked, statusPicked, chosen, footerChosen, tallChosen, pairChosen])
            spy.clear()
        select.value = "2"
        select.enabledOptions = []
        inside.value = "1"
        sort.value = "artist"
        behind = 0
        mouseMove(test, width - 5, height - 5)
    }
    // Opened as the keyboard opens it.
    function openedBy(control, key, menu) {
        control.forceActiveFocus()
        keyClick(key)
        const surface = menu || findChild(control, "selectOptions")
        tryCompare(surface, "opened", true)
        return surface
    }
    function marked(menu) {
        return Array.from(menu.entryItems).filter((line) => line.entry && line.entry.focused).map((line) => line.entry.text)
    }

    function test_a_select_opened_with_the_keyboard_is_chosen_with_it_data() {
        return [
            { tag: "down, enter", keys: [Qt.Key_Down, Qt.Key_Return], value: "3" },
            { tag: "down, space", keys: [Qt.Key_Down, Qt.Key_Space], value: "3" },
            { tag: "up, keypad enter", keys: [Qt.Key_Up, Qt.Key_Enter], value: "1" },
            { tag: "home", keys: [Qt.Key_Home, Qt.Key_Return], value: "1" },
            { tag: "end", keys: [Qt.Key_End, Qt.Key_Return], value: "4" },
            { tag: "past the end", keys: [Qt.Key_End, Qt.Key_Down, Qt.Key_Return], value: "4" },
            { tag: "past the start", keys: [Qt.Key_Home, Qt.Key_Up, Qt.Key_Return], value: "1" },
            { tag: "at once", keys: [Qt.Key_Return], value: "2" }
        ]
    }
    function test_a_select_opened_with_the_keyboard_is_chosen_with_it(row) {
        const menu = openedBy(select, Qt.Key_Space)
        compare(marked(menu), ["Two"], "it says where the keys start")
        for (const key of row.keys)
            keyClick(key)
        compare(picked.count, 1)
        compare(select.value, row.value)
        tryCompare(menu, "visible", false)
        verify(select.activeFocus, "the select has the keyboard again")
    }
    function test_options_that_cannot_be_taken_are_passed_over() {
        select.enabledOptions = [false, true, false, true]
        const menu = openedBy(select, Qt.Key_Return)
        keyClick(Qt.Key_Down)
        compare(marked(menu), ["Four"])
        keyClick(Qt.Key_Home)
        compare(marked(menu), ["Two"])
        keyClick(Qt.Key_Up)
        compare(marked(menu), ["Two"], "nothing above can be taken")
    }
    function test_escape_chooses_nothing_and_gives_the_keyboard_back() {
        const menu = openedBy(select, Qt.Key_Return)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Escape)
        tryCompare(menu, "visible", false)
        compare(picked.count, 0)
        verify(select.activeFocus)
        openedBy(select, Qt.Key_Return)
        compare(marked(menu), ["Two"], "it starts over")
    }
    function test_a_menu_opened_with_the_pointer_marks_nothing_until_a_key_moves() {
        mouseClick(select, 20, select.height / 2)
        const menu = findChild(select, "selectOptions")
        tryCompare(menu, "opened", true)
        compare(marked(menu), [])
        keyClick(Qt.Key_Return)
        compare(picked.count, 0, "Enter takes no line nobody can see")
        verify(menu.opened)
        keyClick(Qt.Key_Down)
        compare(marked(menu), ["Three"], "from the chosen one on")
        keyClick(Qt.Key_Return)
        compare(select.value, "3")
    }
    function test_the_pointer_still_chooses() {
        mouseClick(select, 20, select.height / 2)
        const menu = findChild(select, "selectOptions")
        tryCompare(menu, "opened", true)
        const line = Array.from(menu.entryItems).find((item) => item.entry && item.entry.text === "Four")
        waitForRendering(line)
        mouseMove(line, line.width / 2, line.height / 2)
        compare(marked(menu), [], "hovering is not marking")
        mouseClick(line, line.width / 2, line.height / 2)
        compare(select.value, "4")
        compare(picked.count, 1)
    }
    function test_in_a_dialog_the_keys_are_the_menus_alone() {
        dialog.open()
        tryCompare(dialog, "opened", true)
        let menu = openedBy(inside, Qt.Key_Space)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Return)
        compare(inside.value, "2")
        tryCompare(menu, "visible", false)
        verify(dialog.opened)
        menu = openedBy(inside, Qt.Key_Return)
        keyClick(Qt.Key_Escape)
        tryCompare(menu, "visible", false)
        verify(dialog.opened, "Escape closes the menu alone")
        verify(inside.activeFocus)
        compare(insidePicked.count, 1)
        compare(behind, 0, "the dialog saw no key")
        keyClick(Qt.Key_Escape)
        tryCompare(dialog, "visible", false)
    }
    function test_a_sort_and_a_state_answer_as_a_select() {
        const orders = findChild(sort, "sortMenu")
        openedBy(sort.children[0], Qt.Key_Space, orders)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        compare(marked(orders), ["Year"])
        keyClick(Qt.Key_Return)
        compare(sort.value, "year")
        verify(sort.children[0].activeFocus)
        status.children[1].forceActiveFocus()
        keyClick(Qt.Key_Space)
        tryVerify(() => !status.children[1].activeFocus)
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_Return)
        compare(statusPicked.count, 1)
        compare(statusPicked.signalArguments[0][0], "remove")
    }
    function test_headings_separators_and_the_footer() {
        openedBy(opener, Qt.Key_Return, actions)
        keyClick(Qt.Key_Down)
        compare(marked(actions), ["Play"])
        keyClick(Qt.Key_Down)
        compare(marked(actions), ["Remove"])
        keyClick(Qt.Key_Return)
        compare(chosen.signalArguments[0][0], 4, "the entry keeps its own index")
        tryCompare(actions, "visible", false)
        openedBy(opener, Qt.Key_Return, actions)
        keyClick(Qt.Key_Tab)
        keyClick(Qt.Key_Return)
        compare(footerChosen.count, 1)
        tryCompare(actions, "visible", false)
        openedBy(opener, Qt.Key_Return, actions)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Return)
        compare(footerChosen.count, 1, "opened again, the keys are the lines' again")
        compare(chosen.count, 2)
    }
    function test_the_marked_line_is_always_in_view() {
        openedBy(tallOpener, Qt.Key_Return, tall)
        const list = findChild(tall, "menuOptions")
        verify(list.contentHeight > list.height)
        function seen() {
            const line = Array.from(tall.entryItems).find((item) => item.entry && item.entry.focused)
            return !!line && line.y >= list.contentY && line.y + line.height <= list.contentY + list.height
        }
        for (let i = 0; i < 12; i++) {
            keyClick(Qt.Key_Down)
            verify(seen(), "after " + (i + 1) + " steps")
        }
        keyClick(Qt.Key_End)
        verify(seen())
        compare(marked(tall), ["Line 29"])
        // A menu that stays open reads its lines again after a choice.
        keyClick(Qt.Key_Return)
        compare(tallChosen.count, 1)
        tall.entries = tall.entries.map((entry) => Object.assign({}, entry, { checked: entry.text === "Line 29" }))
        tryVerify(seen)
        compare(marked(tall), ["Line 29"])
        keyClick(Qt.Key_Up)
        compare(marked(tall), ["Line 28"])
        verify(seen())
    }
    function test_a_line_with_a_branch_opens_it() {
        openedBy(pairOpener, Qt.Key_Return, pair)
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_Return)
        const branch = findChild(pair, "menuBranch")
        tryCompare(branch, "opened", true)
        compare(pairChosen.count, 0)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Return)
        compare(pairChosen.count, 1)
        compare(pairChosen.signalArguments[0][0].act, "jazz")
        tryCompare(pair, "visible", false)
    }
}
