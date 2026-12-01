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
    Component { id: artComponent; DeviceArt {} }
    Component { id: capacityComponent; CapacityBar { width: 500 } }
    readonly property var space: ({ capacity: 1000, available: 400, "this": 300, other: 200, foreign: 100, complete: true, capacity_text: "1000 B", available_text: "400 B",
        this_text: "300 B", other_text: "200 B", foreign_text: "100 B", labels: { "this": "This Chilpa", other: "Other Chilpa", foreign: "Not from Chilpa", free: "Free" } })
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
    function test_sub_tabs_are_page_tabs_for_screen_readers() {
        const tabs = make(tabsComponent)
        const albums = findChild(tabs, "deviceTab_albums"), songs = findChild(tabs, "deviceTab_songs")
        compare(tabs.Accessible.role, Accessible.PageTabList)
        compare(albums.Accessible.role, Accessible.PageTab)
        compare(albums.Accessible.name, "Albums", "the name is the translated text, not the capitalized rendering")
        compare(songs.Accessible.name, "Songs")
        verify(albums.Accessible.selected)
        verify(!songs.Accessible.selected)
        tabs.current = "songs"
        verify(!albums.Accessible.selected)
        verify(songs.Accessible.selected)
        const asked = spy(tabs, "activated")
        albums.Accessible.pressAction()
        compare(asked.count, 1, "the press action activates it like a click")
        compare(asked.signalArguments[0][0], "albums")
        songs.Accessible.pressAction()
        compare(asked.count, 1, "the chosen view asks nothing")
    }
    function test_origin_tag_says_nothing_for_this_chilpa() {
        const tag = make(tagComponent, { tag: "" })
        verify(!tag.visible)
        tag.tag = "Not from Chilpa"
        verify(tag.visible)
        compare(tag.font.capitalization, Font.AllUppercase)
    }
    function test_capacity_bar_draws_each_origin_and_what_a_sync_adds() {
        const bar = make(capacityComponent, { space: test.space, freeText: "400 B free" })
        fuzzyCompare(findChild(bar, "deviceCapacityThis").width, 150, 0.5)
        fuzzyCompare(findChild(bar, "deviceCapacityOther").width, 100, 0.5)
        fuzzyCompare(findChild(bar, "deviceCapacityForeign").width, 50, 0.5)
        compare(findChild(bar, "deviceCapacityAdding").width, 0)
        verify(findChild(bar, "deviceCapacityFreeMark").visible)
        verify(!findChild(bar, "deviceCapacityLow").visible)
        verify(findChild(bar, "deviceCapacityBar").Accessible.name.indexOf("400 B free") >= 0)
        bar.adding = 100
        bar.addingText = "+ 100 B"
        bar.low = true
        fuzzyCompare(findChild(bar, "deviceCapacityAdding").width, 50, 0.5)
        verify(findChild(bar, "deviceCapacityLow").visible)
        verify(!findChild(bar, "deviceCapacityFreeMark").visible)
        bar.adding = 5000
        fuzzyCompare(findChild(bar, "deviceCapacityAdding").width, 200, 0.5, "a sync never draws past the free space")
    }
    function test_capacity_bar_with_unknown_capacity_draws_no_segment() {
        const bar = make(capacityComponent, { space: { capacity: 0, "this": 900, other: 500, foreign: 700, available: 0, complete: true }, freeText: "" })
        const track = findChild(bar, "deviceCapacityBar")
        for (const name of ["This", "Adding", "Other", "Foreign"])
            verify(findChild(bar, "deviceCapacity" + name).width <= track.width, name + " stays inside the track")
        compare(findChild(bar, "deviceCapacityThis").width, 0)
        compare(findChild(bar, "deviceCapacityForeign").width, 0)
        verify(track.clip)
        verify(findChild(bar, "deviceCapacityUnknown").visible)
        verify(track.Accessible.name.indexOf(findChild(bar, "deviceCapacityUnknown").text) >= 0)
    }
    function test_capacity_bar_never_passes_its_track() {
        const bar = make(capacityComponent, { space: { capacity: 1000, "this": 700, other: 600, foreign: 500, available: 100, complete: true }, adding: 80 })
        const track = findChild(bar, "deviceCapacityBar")
        let sum = 0
        for (const name of ["This", "Adding", "Other", "Foreign"])
            sum += findChild(bar, "deviceCapacity" + name).width
        verify(sum <= track.width + 0.5, "the segments sum to " + sum + " of " + track.width)
        verify(!findChild(bar, "deviceCapacityUnknown").visible)
    }
    function test_capacity_bar_says_when_the_figures_are_partial() {
        const bar = make(capacityComponent, { space: { capacity: 1000, "this": 300, other: 200, foreign: 500, available: 0, complete: true } })
        const note = findChild(bar, "deviceCapacityPartial")
        verify(!note.visible)
        bar.space = { capacity: 1000, "this": 300, other: 200, foreign: 500, available: 0, complete: false }
        verify(note.visible)
        verify(findChild(bar, "deviceCapacityBar").Accessible.name.indexOf(note.text) >= 0)
    }

    function test_device_art_draws_by_kind_and_changes_the_picture_only_from_its_menu() {
        const art = make(artComponent, { kind: "card", editable: true })
        compare(art.width, DeviceLayout.artWidth)
        verify(findChild(art, "deviceArtCard").visible)
        verify(!findChild(art, "deviceArtPlayer").visible)
        art.kind = "folder"
        verify(findChild(art, "deviceArtFolder").visible)
        art.kind = "player"
        verify(findChild(art, "deviceArtPlayer").visible)
        const button = findChild(art, "devicePictureButton")
        verify(!button.visible, "no button while the pointer is away")
        mouseMove(art, art.width / 2, art.height / 2)
        tryVerify(() => button.visible)
        const chosen = spy(art, "pictureChosen"), generic = spy(art, "genericAsked")
        mouseClick(art, art.width / 2, art.height / 2, Qt.RightButton)
        const menu = findChild(art, "devicePictureMenu")
        tryVerify(() => menu.opened)
        compare(menu.entries[1].enabled, false, "nothing to undo without a picture")
        menu.chosen(0)
        compare(SystemDialogs.asked[0].kind, "file")
        compare(SystemDialogs.asked[0].asker, "devicePicture")
        compare(chosen.count, 1)
        compare(chosen.signalArguments[0][0], "/music/Chosen")
        menu.close()
        art.picture = "file:///data/device-sync/pictures/p.jpg?v=3"
        verify(findChild(art, "deviceArtPicture").visible)
        verify(!findChild(art, "deviceArtPlayer").visible)
        compare(menu.entries[1].enabled, true)
        menu.chosen(1)
        compare(generic.count, 1)
        art.editable = false
        mouseClick(art, art.width / 2, art.height / 2, Qt.RightButton)
        verify(!menu.opened, "a drawing nobody can change opens no menu")
        art.dim = true
        verify(art.opacity < 1)
    }
}
