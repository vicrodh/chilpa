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
    name: "DeviceParts"
    when: windowShown
    visible: true
    width: 1200
    height: 800
    Component { id: spyComponent; SignalSpy {} }
    Component { id: tabsComponent; SubTabs { options: [{ value: "albums", text: "Albums" }, { value: "songs", text: "Songs" }, { value: "folders", text: "Folders" }]; current: "albums" } }
    Component { id: tagComponent; OriginTag {} }
    function init() {
        ThemeModel.palette = {"surface.window":"#1b1e20","surface.panel":"#232629","text.primary":"#fcfcfc","text.secondary":"#a1a9b1","text.tertiary":"#6e767e","stroke.hairline":"#34373a","fill.field":"#2b2e30","state.selected":"#34373a","state.stripe":"#212426","row.selected":"#3d2225","accent":"#d8323a","text.onAccent":"#ffffff","status.negative":"#e5606d","status.positive":"#27ae60","overlay.button":"#202020","overlay.ink":"#f0f0f0"}
        ThemeModel.rev++
        SystemDialogs.asked = []
        DeviceSync.lastAction = []
    }
    function make(component, properties) { const item = createTemporaryObject(component, test, properties || {}); verify(item); return item }
    function spy(target, signalName) { return createTemporaryObject(spyComponent, test, { target: target, signalName: signalName }) }

    function test_device_tokens_come_from_the_kit() {
        compare(DeviceLayout.tileWidth, Metrics.deviceTileWidth)
        compare(DeviceLayout.narrowWidth, Metrics.deviceNarrowWidth)
        verify(DeviceLayout.artCompactWidth < DeviceLayout.artWidth)
        compare(DeviceLayout.glyph("album"), Icons.disc)
        compare(DeviceLayout.glyph("query"), Icons.filter)
        compare(DeviceLayout.glyph("unknown kind"), Icons.square)
    }
    function test_sub_tabs_choose_by_click_and_by_arrow_keys() {
        const tabs = make(tabsComponent)
        const asked = spy(tabs, "activated")
        const albums = findChild(tabs, "deviceTab_albums"), songs = findChild(tabs, "deviceTab_songs")
        verify(albums !== null && songs !== null)
        compare(albums.font.capitalization, Font.AllUppercase)
        verify(Qt.colorEqual(albums.color, Theme.color.textPrimary))
        verify(Qt.colorEqual(songs.color, Theme.color.textSecondary))
        mouseClick(songs)
        compare(asked.count, 1)
        compare(asked.signalArguments[0][0], "songs")
        mouseClick(albums)
        compare(asked.count, 1, "the chosen view asks nothing")
        tabs.forceActiveFocus()
        keyClick(Qt.Key_Right)
        compare(asked.signalArguments[1][0], "songs")
        tabs.small = true
        verify(Qt.colorEqual(albums.color, Theme.color.accent), "the origin filter's chosen word takes the accent")
        verify(tabs.natural >= albums.implicitWidth + songs.implicitWidth)
        tabs.width = albums.implicitWidth + 1
        verify(tabs.height > albums.height, "the words wrap when the row is narrow")
    }
    function test_origin_tag_says_nothing_for_this_chilpa() {
        const tag = make(tagComponent, { tag: "" })
        verify(!tag.visible)
        tag.tag = "Not from Chilpa"
        verify(tag.visible)
        compare(tag.font.capitalization, Font.AllUppercase)
    }
}
