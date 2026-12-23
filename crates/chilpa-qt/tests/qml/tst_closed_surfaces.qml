import QtQuick
import QtTest
import app.chilpa
import app.chilpa.playlists
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"

// A surface nobody opened is not built: neither its dialog nor its rows.
TestCase {
    id: test
    name: "ClosedSurfaces"
    when: windowShown
    visible: true
    width: 1000
    height: 700

    SelectField { id: field; objectName: "field"; options: ["One", "Two"]; values: ["1", "2"]; value: "1" }
    Menu { id: menu; entries: [{ text: "Play", act: "play" }, { text: "Stop", act: "stop" }] }
    readonly property var many: Array.from({ length: 8 }, (_, i) => ({ text: "Choice " + i, act: "c" + i }))
    Component { id: cascadeFactory; MenuCascade { x: 20; y: 560; entries: [{ text: "Play", act: "play" }, { text: "Add to", submenu: true, children: test.many }] } }
    Component { id: lateFactory; Menu { entries: test.many } }
    PlaylistGive { id: give; anchors.fill: parent }
    RightPanelFrame { id: frame; x: parent.width - width; height: parent.height }

    function test_a_select_has_its_menu_only_once_opened() {
        compare(findChild(field, "selectOptions"), null)
        field.show()
        const options = findChild(field, "selectOptions")
        verify(options)
        tryVerify(() => options.opened)
        compare(options.shown.length, 2)
        options.close()
    }
    function test_a_menu_builds_its_rows_when_it_opens() {
        compare(menu.entryItems.filter(row => row.entry !== undefined).length, 0)
        menu.open()
        tryVerify(() => menu.entryItems.filter(row => row.entry !== undefined).length === 2)
        verify(menu.width >= menu.asked)
        menu.close()
    }
    // Its first opening has the height of its rows already: who lifts it over
    // a button by its height reads the right one.
    function test_a_menu_has_its_height_the_moment_it_opens() {
        const late = createTemporaryObject(lateFactory, test)
        late.open()
        const first = late.height
        verify(first >= 8 * 20, "height " + first)
        waitForRendering(late.contentItem)
        compare(late.height, first)
        late.close()
    }
    function test_a_submenu_near_the_bottom_is_lifted_the_first_time() {
        const cascade = createTemporaryObject(cascadeFactory, test)
        cascade.open()
        tryVerify(() => cascade.opened)
        cascade.showBranch(1, 40)
        const branch = findChild(cascade, "menuBranch")
        tryVerify(() => branch.opened)
        const y = branch.y
        waitForRendering(branch.contentItem)
        verify(branch.contentItem.mapToItem(test, 0, branch.contentItem.height).y <= test.height, "it stays in the window")
        compare(branch.y, y)
        verify(cascade.contentItem.mapToItem(test, 0, 0).y + y + branch.height <= test.height, "placed there, not only kept there")
        cascade.close()
    }
    function test_the_first_ask_opens_the_playlist_picker_once() {
        compare(give.picker, null)
        AddToPlaylist.asked("[1]")
        tryVerify(() => give.picker !== null && give.picker.opened)
        compare(give.picker.trackIdsJson, "[1]")
        AddToPlaylist.asked("[1,2]")
        compare(give.picker.trackIdsJson, "[1,2]")
        give.picker.close()
    }
    function test_the_right_panel_is_built_when_it_first_opens() {
        compare(findChild(frame, "rightPanelContent"), null)
        SettingsModel.queueOpen = true
        frame.open = true
        verify(findChild(frame, "rightPanelContent"))
        SettingsModel.queueOpen = false
        frame.open = false
    }
}
