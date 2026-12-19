import QtQuick
import QtQuick.Window
import QtTest
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/sources/qml/Components" as Presentation

// The approved mount lives with its page: a plugin surface without the
// display contract goes while the page is hidden and comes back with it;
// a display that took the window keeps its surface, and a new revision of
// it loads in place.
TestCase {
    id: test
    name: "PluginViewHost"
    when: windowShown
    visible: true; width: 900; height: 700
    Item {
        id: owner
        width: 900; height: 700
        property int visibility: Window.Windowed
        property var contentItem: owner
    }
    Item { id: page; width: 900; height: 700; property string pluginId: "fixture" }
    Item { id: second; width: 900; height: 700; property string pluginId: "second" }
    PageLifetime { id: lifetime }
    Presentation.PluginViewHost { id: host; width: 900; height: 700; window: owner }
    readonly property var mode: Presentation.DisplayMode
    readonly property string plain: "qrc:/qt/qml/app/chilpa/kit/qml/Primitives/Edge.qml"
    readonly property string display: Qt.resolvedUrl("fixtures/DisplaySurface.qml")
    function offer(id, url) { const next = Object.assign({}, Sources.displays); next[id] = url; Sources.displays = next; Sources.revision++ }
    function init() { page.visible = true; second.visible = true }
    function cleanup() { mode.leave(); mode.unmount(second); mode.unmount(page); Sources.displays = {} }
    // The window is the display's, so the page under it is hidden.
    function holdTheWindow(mount) {
        offer("fixture", display + "?revision=1")
        mode.mount(page)
        tryVerify(() => mount.item !== null && mode.active)
        page.visible = false
    }
    function test_a_plain_surface_goes_while_its_page_is_hidden() {
        const mount = findChild(host, "pluginDisplayLoader")
        offer("fixture", plain)
        mode.mount(page)
        tryVerify(() => mount.item !== null)
        verify(!mode.active)
        page.visible = false
        tryVerify(() => mount.item === null)
        page.visible = true
        tryVerify(() => mount.item !== null)
    }
    function test_a_display_keeps_its_surface_while_it_holds_the_window() {
        const mount = findChild(host, "pluginDisplayLoader")
        holdTheWindow(mount)
        wait(0)
        verify(mount.item !== null)
        compare(mode.surface, mount.item)
    }
    function test_a_new_revision_of_a_display_loads_in_place() {
        const mount = findChild(host, "pluginDisplayLoader")
        holdTheWindow(mount)
        const old = mount.item
        let dropped = 0
        const watch = () => { if (!mount.active) dropped++ }
        mount.activeChanged.connect(watch)
        offer("fixture", display + "?revision=2")
        tryVerify(() => mount.item !== null && mount.item !== old && mode.surface === mount.item)
        mount.activeChanged.disconnect(watch)
        compare(dropped, 0)
        compare(String(mount.source), display + "?revision=2")
        verify(mode.active)
    }
    function test_another_display_asked_while_one_holds_the_window_loads() {
        const mount = findChild(host, "pluginDisplayLoader")
        holdTheWindow(mount)
        const old = mount.item
        offer("second", display + "?revision=3")
        second.visible = false
        mode.mount(second)
        tryVerify(() => mount.item !== null && mount.item !== old && mode.pluginId === "second" && mode.surface === mount.item)
        compare(String(mount.source), display + "?revision=3")
        verify(mode.active)
    }
    function test_leaving_and_retiring_a_display_page_allows_reopening_any_display() {
        const mount = findChild(host, "pluginDisplayLoader")
        holdTheWindow(mount)
        mode.leave()
        lifetime.cancel(page)
        mode.unmount(page)
        tryVerify(() => mount.item === null && !mode.active)

        offer("second", display + "?revision=4")
        second.visible = true
        mode.mount(second)
        tryVerify(() => mount.item !== null && mode.pluginId === "second" && mode.active)

        mode.leave()
        lifetime.cancel(second)
        mode.unmount(second)
        tryVerify(() => mount.item === null && !mode.active)

        page.visible = true
        mode.mount(page)
        tryVerify(() => mount.item !== null && mode.pluginId === "fixture" && mode.active)
    }
    function test_retiring_a_plain_trusted_ui_page_allows_reopening() {
        const mount = findChild(host, "pluginDisplayLoader")
        offer("fixture", plain)
        mode.mount(page)
        tryVerify(() => mount.item !== null)
        lifetime.cancel(page)
        mode.unmount(page)
        tryVerify(() => mount.item === null)

        offer("second", display + "?revision=5")
        mode.mount(second)
        tryVerify(() => mount.item !== null && mode.pluginId === "second" && mode.active)
    }
    Component { id: zeroDeck; Item { property var transport; property var display } }
    Item {
        id: zeroSurface
        property var display: QtObject {
            property int version: 1; property var host: null
            property bool useCustomPlayer: true; property Component playerComponent: zeroDeck
            property real playerExtent: 0; property string playerDock: "bottom"
            function command(action) {}
        }
    }
    function test_zero_player_extent_and_reentry_while_portal_mounted() {
        offer("fixture", display + "?revision=6")
        mode.mount(page); mode.bind(zeroSurface)
        verify(mode.customPlayer)
        compare(mode.playerExtent, 0)
        mode.requested = false
        mode.surface = null
        mode.ask("fixture", "enter")
        verify(mode.requested)
    }
}
