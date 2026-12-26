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

    // As the list of playback devices: rows its owner tells apart by more than
    // their text, read again while the menu is open.
    readonly property var devices: [{ text: "This computer", act: "local", checked: true }, { text: "Network", note: true }, { text: "Kitchen", act: "connect", protocol: "a", id: "1" }, { text: "Kitchen", act: "connect", protocol: "b", id: "1" }, { text: "Hall", act: "connect", protocol: "b", id: "2" }]
    // What had the keyboard when the menu came up from a right click.
    Item {
        id: page
        y: 300; width: 40; height: 40
        Keys.onPressed: (event) => { test.behind++; event.accepted = true }
        Menu { id: picker; entries: test.devices; footerEntries: [{ text: "Details" }] }
    }
    SelectField {
        id: long
        y: 350; width: 200
        property int first: 0
        values: Array.from({ length: 40 }, (_, i) => String(i + first))
        options: values.map((value) => "Option a" + value)
        value: "37"
        onPicked: (next) => value = next
    }
    SelectField {
        id: rich
        y: 400; width: 200; rich: true
        values: ["1", "2", "3"]
        options: values.map((value) => "Rich " + value)
        value: "1"
        onPicked: (next) => value = next
    }

    SignalSpy { id: picked; target: select; signalName: "picked" }
    SignalSpy { id: insidePicked; target: inside; signalName: "picked" }
    SignalSpy { id: statusPicked; target: status; signalName: "picked" }
    SignalSpy { id: chosen; target: actions; signalName: "chosen" }
    SignalSpy { id: footerChosen; target: actions; signalName: "footerChosen" }
    SignalSpy { id: tallChosen; target: tall; signalName: "chosen" }
    SignalSpy { id: pickerChosen; target: picker; signalName: "chosen" }
    SignalSpy { id: pickerFooter; target: picker; signalName: "footerChosen" }
    SignalSpy { id: longPicked; target: long; signalName: "picked" }
    SignalSpy { id: richPicked; target: rich; signalName: "picked" }
    SignalSpy { id: pairChosen; target: pair; signalName: "actionChosen" }

    function cleanup() {
        for (const surface of [findChild(select, "selectOptions"), findChild(inside, "selectOptions"), findChild(sort, "sortMenu"), findChild(long, "selectOptions"), findChild(rich, "selectOptions"), actions, tall, pair, picker, dialog]) {
            if (!surface)
                continue
            surface.close()
            tryCompare(surface, "visible", false)
        }
        for (const spy of [picked, insidePicked, statusPicked, chosen, footerChosen, tallChosen, pairChosen, pickerChosen, pickerFooter, longPicked, richPicked])
            spy.clear()
        select.value = "2"
        select.enabledOptions = []
        inside.value = "1"
        sort.value = "artist"
        picker.entries = devices
        long.first = 0
        long.value = "37"
        rich.values = ["1", "2", "3"]
        rich.value = "1"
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

    function openedByPointer() {
        page.forceActiveFocus()
        picker.open()
        tryCompare(picker, "opened", true)
        verify(!page.activeFocus)
        return picker
    }
    // A key held down. X11 sends each repeat as a release and a press, and Qt
    // says they are repeats only when both had arrived.
    function hold(key, repeats) {
        keyPress(key)
        for (let i = 0; i < repeats; i++) {
            wait(i === 0 ? 200 : 30)
            keyRelease(key)
            keyPress(key)
        }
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
        tryCompare(picked, "count", 1)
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
        wait(100)
        compare(picked.count, 0, "Enter takes no line nobody can see")
        verify(menu.opened)
        keyClick(Qt.Key_Down)
        compare(marked(menu), ["Three"], "from the chosen one on")
        keyClick(Qt.Key_Return)
        tryCompare(select, "value", "3")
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
        tryCompare(inside, "value", "2")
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
        tryCompare(sort, "value", "year")
        verify(sort.children[0].activeFocus)
        status.children[1].forceActiveFocus()
        keyClick(Qt.Key_Space)
        tryVerify(() => !status.children[1].activeFocus)
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_Return)
        tryCompare(statusPicked, "count", 1)
        compare(statusPicked.signalArguments[0][0], "remove")
    }
    function test_headings_separators_and_the_footer() {
        openedBy(opener, Qt.Key_Return, actions)
        keyClick(Qt.Key_Down)
        compare(marked(actions), ["Play"])
        keyClick(Qt.Key_Down)
        compare(marked(actions), ["Remove"])
        keyClick(Qt.Key_Return)
        tryCompare(chosen, "count", 1)
        compare(chosen.signalArguments[0][0], 4, "the entry keeps its own index")
        tryCompare(actions, "visible", false)
        openedBy(opener, Qt.Key_Return, actions)
        // The same key again, no sooner than a finger can.
        wait(50)
        keyClick(Qt.Key_Tab)
        keyClick(Qt.Key_Return)
        tryCompare(footerChosen, "count", 1)
        tryCompare(actions, "visible", false)
        openedBy(opener, Qt.Key_Return, actions)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Return)
        tryCompare(chosen, "count", 2)
        compare(footerChosen.count, 1, "opened again, the keys are the lines' again")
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
        tryCompare(tallChosen, "count", 1)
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
        tryCompare(pairChosen, "count", 1)
        compare(pairChosen.signalArguments[0][0].act, "jazz")
        tryCompare(pair, "visible", false)
    }

    // ---- With a search
    function test_what_is_typed_keeps_the_marked_line_in_view_data() {
        return [{ tag: "opened with a key", keyed: true }, { tag: "opened with the pointer", keyed: false }]
    }
    function test_what_is_typed_keeps_the_marked_line_in_view(row) {
        if (row.keyed)
            openedBy(long, Qt.Key_Space)
        else
            mouseClick(long, 20, long.height / 2)
        const menu = findChild(long, "selectOptions")
        tryCompare(menu, "opened", true)
        tryVerify(() => findChild(menu, "optionSearch").editing)
        const list = findChild(menu, "menuOptions")
        compare(marked(menu), ["Option a37"])
        verify(list.contentY > 0, "it opens on the chosen one")
        keyClick(Qt.Key_A)
        tryCompare(list, "count", 40)
        wait(50)
        compare(marked(menu), ["Option a0"])
        compare(list.contentY, 0)
        keyClick(Qt.Key_Down)
        compare(marked(menu), ["Option a1"])
        keyClick(Qt.Key_Return)
        tryCompare(longPicked, "count", 1)
        compare(long.value, "1")
        tryCompare(menu, "visible", false)
    }
    function test_with_a_search_the_mark_stays_on_its_choice_too() {
        const menu = openedBy(long, Qt.Key_Space)
        tryVerify(() => findChild(menu, "optionSearch").editing)
        keyClick(Qt.Key_Up)
        compare(marked(menu), ["Option a36"])
        long.first = 1
        wait(50)
        compare(marked(menu), ["Option a36"])
        keyClick(Qt.Key_Return)
        tryCompare(longPicked, "count", 1)
        compare(long.value, "36")
    }
    function test_a_pointer_left_on_the_list_does_not_move_the_mark_when_it_is_read_again() {
        const menu = openedBy(long, Qt.Key_Space)
        tryVerify(() => findChild(menu, "optionSearch").editing)
        keyClick(Qt.Key_A)
        wait(50)
        const line = Array.from(menu.entryItems).find((item) => item.entry && item.entry.text === "Option a2")
        waitForRendering(line)
        mouseMove(line, line.width / 2, line.height / 2)
        tryCompare(line, "hovered", true)
        compare(marked(menu), ["Option a2"], "with a search the pointer marks")
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        compare(marked(menu), ["Option a4"])
        long.first = 1
        wait(150)
        compare(marked(menu), ["Option a4"])
    }
    // The first result is a choice as any other once it is the marked one.
    function test_a_result_that_comes_in_first_does_not_take_the_mark() {
        const menu = openedBy(long, Qt.Key_Space)
        tryVerify(() => findChild(menu, "optionSearch").editing)
        long.first = 5
        keyClick(Qt.Key_A)
        tryVerify(() => marked(menu)[0] === "Option a5")
        wait(50)
        long.first = 0
        wait(50)
        compare(marked(menu), ["Option a5"])
    }

    // ---- Lines read again while it is open
    function test_the_mark_stays_on_its_choice_when_the_lines_are_read_again() {
        openedByPointer()
        for (let i = 0; i < 2; i++)
            keyClick(Qt.Key_Down)
        const last = () => Array.from(picker.entryItems).find((line) => line.entry && line.entry.focused)?.entry
        compare(last().protocol, "b", "the second Kitchen")
        picker.entries = [devices[0], devices[1], { text: "Attic", act: "connect", protocol: "a", id: "9" }].concat(devices.slice(2))
        compare(last().protocol, "b")
        compare(last().text, "Kitchen")
        wait(50)
        keyClick(Qt.Key_Return)
        tryCompare(pickerChosen, "count", 1)
        compare(pickerChosen.signalArguments[0][0], 4)
    }
    function test_a_choice_that_is_gone_leaves_no_mark() {
        openedByPointer()
        for (let i = 0; i < 2; i++)
            keyClick(Qt.Key_Down)
        picker.entries = [devices[0], devices[1], devices[2], devices[4]]
        compare(marked(picker), [], "not on the one that took its place")
        keyClick(Qt.Key_Return)
        wait(100)
        compare(pickerChosen.count, 0)
        verify(picker.opened)
        picker.entries = devices
        compare(marked(picker), ["Kitchen"], "back, it is the choice again")
        // The same device under another action is another choice.
        picker.entries = devices.map((entry) => entry.act === "connect" ? Object.assign({}, entry, { act: "forget" }) : entry)
        compare(marked(picker), [])
        keyClick(Qt.Key_Down)
        compare(marked(picker), ["Kitchen"], "and the keys start over")
    }
    function test_a_rich_select_keeps_its_choice_when_the_options_are_read_again() {
        const menu = openedBy(rich, Qt.Key_Return)
        keyClick(Qt.Key_Down)
        compare(marked(menu), ["Rich 2"])
        rich.values = ["0", "1", "2", "3"]
        compare(marked(menu), ["Rich 2"])
        rich.values = ["0", "1", "3"]
        compare(marked(menu), [])
        rich.values = ["0", "1", "2", "3"]
        keyClick(Qt.Key_Return)
        tryCompare(richPicked, "count", 1)
        compare(rich.value, "2")
    }

    // ---- A key held down
    function test_a_held_key_chooses_once_and_nothing_of_it_is_left_data() {
        return [{ tag: "space", key: Qt.Key_Space }, { tag: "enter", key: Qt.Key_Return }]
    }
    function test_a_held_key_chooses_once_and_nothing_of_it_is_left(row) {
        openedByPointer()
        keyClick(Qt.Key_End)
        hold(row.key, 5)
        compare(pickerChosen.count, 0, "still down")
        verify(picker.opened)
        keyRelease(row.key)
        tryCompare(pickerChosen, "count", 1)
        compare(pickerChosen.signalArguments[0][0], 4)
        tryCompare(picker, "visible", false)
        verify(page.activeFocus)
        wait(50)
        compare(behind, 0)
    }
    // A key only tapped chooses as it is let go, whatever the frames take.
    function test_a_tap_does_not_wait() {
        openedByPointer()
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_Return)
        compare(pickerChosen.count, 1)
    }
    function test_a_held_key_on_the_footer_leaves_nothing_either() {
        openedByPointer()
        keyClick(Qt.Key_Tab)
        hold(Qt.Key_Return, 5)
        keyRelease(Qt.Key_Return)
        tryCompare(pickerFooter, "count", 1)
        wait(50)
        compare(pickerChosen.count, 0)
        compare(behind, 0)
    }
    function test_the_key_that_opened_it_does_not_choose_data() {
        return [
            { tag: "simple", control: select, spy: picked }, { tag: "simple, space", control: select, spy: picked, key: Qt.Key_Space },
            { tag: "with a search", control: long, spy: longPicked }, { tag: "with a search, space", control: long, spy: longPicked, key: Qt.Key_Space },
            { tag: "rich", control: rich, spy: richPicked }
        ]
    }
    function test_the_key_that_opened_it_does_not_choose(row) {
        const key = row.key || Qt.Key_Return
        row.control.forceActiveFocus()
        hold(key, 5)
        keyRelease(key)
        wait(100)
        compare(row.spy.count, 0)
        const menu = findChild(row.control, "selectOptions")
        verify(menu.opened)
        compare(findChild(menu, "optionSearch").text, "")
        keyClick(Qt.Key_Up)
        keyClick(Qt.Key_Return)
        tryCompare(menu, "visible", false)
        if (row.control !== rich)
            compare(row.spy.count, 1)
    }
    function test_a_held_enter_in_the_search_or_a_rich_select_chooses_once_data() {
        return [{ tag: "with a search", control: long, spy: longPicked, value: "36", key: Qt.Key_Up }, { tag: "rich", control: rich, spy: richPicked, value: "2", key: Qt.Key_Down }]
    }
    function test_a_held_enter_in_the_search_or_a_rich_select_chooses_once(row) {
        const menu = openedBy(row.control, Qt.Key_Return)
        wait(50)
        keyClick(row.key)
        hold(Qt.Key_Return, 5)
        keyRelease(Qt.Key_Return)
        wait(100)
        compare(row.spy.count, 1)
        compare(row.control.value, row.value)
        verify(!menu.opened, "and did not open it again")
        verify(row.control.activeFocus)
    }
    function test_other_keys_wait_for_the_one_held_and_escape_does_not() {
        openedByPointer()
        keyClick(Qt.Key_End)
        keyPress(Qt.Key_Return)
        keyClick(Qt.Key_Up)
        compare(marked(picker), ["Hall"], "what is chosen is what was marked")
        keyClick(Qt.Key_Tab)
        keyRelease(Qt.Key_Return)
        wait(100)
        compare(pickerFooter.count, 0, "the footer was not what it was pressed on")
        compare(pickerChosen.count, 0)
        picker.close()
        openedByPointer()
        keyPress(Qt.Key_Return)
        keyClick(Qt.Key_Escape)
        keyRelease(Qt.Key_Return)
        tryCompare(picker, "visible", false)
        wait(50)
        compare(pickerChosen.count, 0)
        openedByPointer()
        keyClick(Qt.Key_Down)
        compare(marked(picker), ["Kitchen"], "nothing is held any more")
    }
}
