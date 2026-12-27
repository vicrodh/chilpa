import QtQuick
import QtTest
import app.chilpa.kit
import "../../qml/Patterns"

// The section of Settings: nothing is thrown away without asking, and the rows
// follow a switch turned from the page of Moods.
TestCase {
    id: test
    name: "MoodsSettings"
    when: windowShown
    visible: true
    width: 700
    height: 500

    QtObject {
        id: rows
        property var pressed: []
        property int reads: 0
        function press(key) { pressed = pressed.concat([key]) }
        function refresh() { reads++ }
    }
    MoodsSettings { id: section; rows: rows; current: true }

    function init() { rows.pressed = []; rows.reads = 0; section.current = true }

    function test_it_asks_before_it_removes_what_it_learned() {
        verify(!section.press("moods.progress"), "the other rows are not its business")
        verify(section.press("moods.forget"))
        const dialog = findChild(section, "moodsForgetConfirmation")
        tryCompare(dialog, "opened", true)
        waitForRendering(dialog.contentItem)
        mouseClick(findChild(dialog.contentItem, "confirmationCancel"))
        tryCompare(dialog, "opened", false)
        compare(rows.pressed, [])
        section.press("moods.forget")
        tryCompare(dialog, "opened", true)
        waitForRendering(dialog.contentItem)
        mouseClick(findChild(dialog.contentItem, "confirmationAccept"))
        compare(rows.pressed, ["moods.forget"])
        tryCompare(dialog, "opened", false)
    }

    function test_its_rows_follow_a_switch_turned_elsewhere() {
        Prefs.rev++
        compare(rows.reads, 1)
        section.current = false
        Prefs.rev++
        compare(rows.reads, 1, "another section is on screen")
    }
}
