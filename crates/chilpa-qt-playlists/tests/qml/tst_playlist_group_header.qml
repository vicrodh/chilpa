import QtQuick
import QtTest
import "../../qml/Components"

// A group of the sidebar folds with a click and leaves the keyboard where it
// was: the space bar still plays and pauses. From the keyboard it folds with
// Space and with Return.
TestCase {
    id: test
    name: "PlaylistGroupHeader"
    when: windowShown
    visible: true
    width: 300
    height: 200
    property int folds: 0
    property int plays: 0
    Item {
        id: page
        anchors.fill: parent
        focus: true
        Keys.onSpacePressed: test.plays++
        PlaylistGroupHeader { id: group; width: 280; height: 32; title: "Cloud"; count: 3; onToggled: test.folds++ }
    }
    function init() { folds = 0; plays = 0; page.forceActiveFocus() }
    function test_a_click_folds_and_leaves_the_keyboard() {
        mouseClick(group)
        compare(folds, 1)
        verify(!group.activeFocus, "the click took the keyboard")
        keyClick(Qt.Key_Space)
        compare(folds, 1, "the space bar folded it again")
        compare(plays, 1)
    }
    function test_the_keyboard_folds_it() {
        group.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        keyClick(Qt.Key_Return)
        compare(folds, 2)
    }
}
