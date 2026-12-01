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
    Component { id: tileComponent; AlbumTile { width: 140; title: "Kind of Blue"; detail: "Miles Davis · 5 tracks" } }
    Component {
        id: barComponent
        DeviceViewBar { width: 1100; prefix: "probe"; tabs: [{value:"albums",text:"Albums"},{value:"songs",text:"Songs"}]; tab: "albums"
            filters: [{value:"all",text:"All"},{value:"foreign",text:"Not from Chilpa"}]; filter: "all"; placeholder: "Search the player…"; reloadTip: "Read the player again" }
    }
    Component { id: rowComponent; DeviceItemRow { width: 1000 } }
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
    readonly property string clearPng: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="
    function test_device_picture_is_drawn_as_it_is_by_a_plain_image() {
        const art = make(artComponent, { kind: "player", editable: true, picture: clearPng })
        const picture = findChild(art, "deviceArtPicture")
        verify(picture.visible)
        verify(picture.paintedWidth !== undefined, "a plain Image, not the cover tile")
        compare(picture.fillMode, Image.PreserveAspectFit)
        verify(picture.asynchronous)
        verify(String(picture.source).indexOf("image://contained") < 0, "not flattened to RGB over a dominant-color field")
        verify(picture.sourceSize.width > 0 && picture.sourceSize.width <= DeviceLayout.artWidth * 4)
        tryCompare(picture, "status", Image.Ready)
    }
    function test_device_art_menu_opens_from_the_keyboard_and_the_button_shows_with_focus() {
        const art = make(artComponent, { kind: "player", editable: true })
        const button = findChild(art, "devicePictureButton")
        const menu = findChild(art, "devicePictureMenu")
        verify(art.activeFocusOnTab)
        verify(!button.visible)
        art.forceActiveFocus()
        verify(art.activeFocus)
        tryVerify(() => button.visible, 1000)
        keyClick(Qt.Key_Menu)
        tryVerify(() => menu.opened)
        menu.close()
        tryVerify(() => !menu.opened)
        keyClick(Qt.Key_F10, Qt.ShiftModifier)
        tryVerify(() => menu.opened)
        menu.close()
        const fixed = make(artComponent, { kind: "player" })
        verify(!fixed.activeFocusOnTab, "a drawing nobody can change takes no focus")
    }
    function test_device_art_actions_have_accessible_names() {
        const art = make(artComponent, { kind: "player", editable: true })
        verify(art.Accessible.name !== "")
        const button = findChild(art, "devicePictureButton")
        compare(button.Accessible.name, "Change picture")
        compare(button.Accessible.role, Accessible.Button)
        const menu = findChild(art, "devicePictureMenu")
        verify(!menu.opened)
        art.openAtCenter()
        tryVerify(() => menu.opened)
    }
    function test_device_art_menu_opens_on_press_and_hold() {
        const art = make(artComponent, { kind: "player", editable: true })
        const menu = findChild(art, "devicePictureMenu")
        mousePress(art, art.width / 2, art.height / 2)
        wait(900)
        tryVerify(() => menu.opened)
        mouseRelease(art, art.width / 2, art.height / 2)
    }
    function test_album_tile_marks_a_missing_cover_checks_and_opens() {
        const tile = make(tileComponent, { tag: "Not from Chilpa", cover: "none", checkable: true, stageable: true, openable: true })
        compare(tile.implicitHeight, tile.width + DeviceLayout.tileText)
        verify(findChild(tile, "deviceNoCover").visible)
        compare(findChild(tile, "deviceOriginTag").text, "Not from Chilpa")
        const opened = spy(tile, "opened"), toggled = spy(tile, "toggled")
        const check = findChild(tile, "deviceTileCheck")
        verify(check.visible)
        mouseClick(check, check.width / 2, check.height / 2)
        compare(toggled.count, 1)
        compare(opened.count, 0)
        mouseClick(tile, tile.width / 2, tile.width / 2)
        compare(opened.count, 1)
        tile.cover = "embedded"
        tile.tag = ""
        verify(!findChild(tile, "deviceNoCover").visible)
        verify(!findChild(tile, "deviceOriginTag").visible, "this Chilpa's music wears no tag")
        tile.openable = false
        mouseClick(tile, tile.width / 2, tile.width / 2)
        compare(toggled.count, 2, "a card that does not open is checked from its cover")
        tile.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(toggled.count, 3)
    }
    function test_item_row_checks_files_from_elsewhere_and_opens_albums() {
        const row = make(rowComponent, { entry: { id: "album:3", kind: "album", title: "Blue", detail: "Artist · 1 track", origin: "other", origin_label: "Other Chilpa · mini",
            cover: "none", size: "10 MiB", stageable: true, checked: false, open: true } })
        const opened = spy(row, "opened"), toggled = spy(row, "toggled")
        verify(findChild(row, "deviceRowCheck").visible)
        verify(findChild(row, "deviceRowNoCover").visible)
        compare(findChild(row, "deviceRowOrigin").text, "Other Chilpa · mini")
        mouseClick(findChild(row, "deviceRowCheck"))
        compare(toggled.signalArguments[0][0], "album:3")
        mouseClick(row, row.width / 2, row.height / 2)
        compare(opened.signalArguments[0][0], "album:3")
        row.entry = Object.assign({}, row.entry, { open: false, stageable: false, cover: "embedded" })
        verify(!findChild(row, "deviceRowCheck").visible)
        verify(!findChild(row, "deviceRowNoCover").visible)
        mouseClick(row, row.width / 2, row.height / 2)
        compare(opened.count, 1)
        compare(toggled.count, 1)
        row.narrow = true
        verify(!findChild(row, "deviceRowOrigin").visible, "a narrow window keeps the name and the size")
    }
    function test_tile_keys_enter_opens_and_space_checks() {
        const tile = make(tileComponent, { checkable: true, stageable: true, openable: true })
        const opened = spy(tile, "opened"), toggled = spy(tile, "toggled")
        tile.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(opened.count, 1)
        compare(toggled.count, 0)
        keyClick(Qt.Key_Space)
        compare(opened.count, 1)
        compare(toggled.count, 1)
        tile.openable = false
        keyClick(Qt.Key_Return)
        compare(toggled.count, 2, "a card that only checks toggles with either key")
        tile.openable = true
        tile.checkable = false
        keyClick(Qt.Key_Space)
        compare(opened.count, 2, "a card that only opens opens with either key")
    }
    function test_tile_announces_its_check() {
        const tile = make(tileComponent, { title: "Blue", tag: "Other Chilpa", checkable: true, stageable: true, openable: true })
        verify(tile.Accessible.checkable)
        verify(!tile.Accessible.checked)
        verify(tile.Accessible.name.indexOf("Blue") >= 0 && tile.Accessible.name.indexOf("Other Chilpa") >= 0)
        const opened = spy(tile, "opened"), toggled = spy(tile, "toggled")
        tile.Accessible.toggleAction()
        compare(toggled.count, 1)
        tile.Accessible.pressAction()
        compare(opened.count, 1)
        tile.checked = true
        verify(tile.Accessible.checked)
    }
    function test_tile_that_is_not_stageable_cannot_be_checked() {
        const tile = make(tileComponent, { checkable: true, stageable: false, openable: false })
        const toggled = spy(tile, "toggled")
        verify(!findChild(tile, "deviceTileCheck").visible)
        verify(!tile.Accessible.checkable)
        tile.forceActiveFocus()
        keyClick(Qt.Key_Space)
        mouseClick(tile, tile.width / 2, tile.width / 2)
        tile.Accessible.toggleAction()
        compare(toggled.count, 0)
    }
    function test_row_keys_enter_opens_and_space_checks() {
        const row = make(rowComponent, { entry: { id: "album:3", kind: "album", title: "Blue", stageable: true, checked: false, open: true } })
        const opened = spy(row, "opened"), toggled = spy(row, "toggled")
        row.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(opened.count, 1)
        compare(toggled.count, 0)
        keyClick(Qt.Key_Space)
        compare(opened.count, 1)
        compare(toggled.signalArguments[0][0], "album:3")
        row.entry = Object.assign({}, row.entry, { open: false })
        keyClick(Qt.Key_Return)
        compare(toggled.count, 2)
        row.entry = Object.assign({}, row.entry, { open: true, stageable: false })
        keyClick(Qt.Key_Space)
        compare(opened.count, 2)
        compare(toggled.count, 2, "files from this computer are never checked")
    }
    function test_row_announces_its_check() {
        const row = make(rowComponent, { entry: { id: "album:3", kind: "album", title: "Blue", origin_label: "Other Chilpa", stageable: true, checked: false, open: true } })
        compare(row.Accessible.role, Accessible.ListItem)
        verify(row.Accessible.name.indexOf("Blue") >= 0 && row.Accessible.name.indexOf("Other Chilpa") >= 0)
        verify(row.Accessible.checkable)
        verify(!row.Accessible.checked)
        row.entry = Object.assign({}, row.entry, { checked: true })
        verify(row.Accessible.checked)
        const opened = spy(row, "opened"), toggled = spy(row, "toggled")
        row.Accessible.pressAction()
        compare(opened.count, 1)
        row.Accessible.toggleAction()
        compare(toggled.count, 1)
        row.entry = Object.assign({}, row.entry, { stageable: false })
        verify(!row.Accessible.checkable)
        row.Accessible.toggleAction()
        compare(toggled.count, 1)
    }
    function test_view_bar_asks_for_views_origins_layout_search_and_reading() {
        const bar = make(barComponent)
        verify(!bar.stacked)
        const tab = spy(bar, "tabAsked"), filter = spy(bar, "filterAsked"), layout = spy(bar, "layoutAsked"), search = spy(bar, "searchEdited"), reload = spy(bar, "reloadAsked")
        mouseClick(findChild(bar, "probeView_songs"))
        compare(tab.signalArguments[0][0], "songs")
        mouseClick(findChild(bar, "probeOrigin_foreign"))
        compare(filter.signalArguments[0][0], "foreign")
        mouseClick(findChild(bar, "probeList"))
        compare(layout.signalArguments[0][0], false)
        mouseClick(findChild(bar, "probeGrid"))
        compare(layout.count, 1, "the layout in use asks nothing")
        findChild(bar, "probeSearch").text = "Blue"
        compare(search.signalArguments[0][0], "Blue")
        bar.query = "Blue"
        compare(search.count, 1, "the facade's own query is not sent back")
        mouseClick(findChild(bar, "probeReload"))
        compare(reload.count, 1)
        bar.width = 420
        verify(bar.stacked)
        verify(findChild(bar, "probeSearch").mapToItem(bar, 0, 0).y > findChild(bar, "probeView_albums").mapToItem(bar, 0, 0).y)
        bar.busy = true
        verify(!findChild(bar, "probeSearch").enabled)
    }
    function test_a_narrow_view_bar_asks_the_origin_in_a_menu() {
        const bar = make(barComponent, { width: 700, narrow: true })
        const filter = spy(bar, "filterAsked")
        verify(!findChild(bar, "probeOrigin_foreign").visible)
        const button = findChild(bar, "probeOriginMenu")
        verify(button.visible)
        compare(button.text, "Origin: All")
        mouseClick(button)
        const menu = findChild(bar, "probeOriginChoices")
        tryVerify(() => menu.opened)
        compare(menu.entries[0].checked, true)
        menu.chosen(1)
        compare(filter.signalArguments[0][0], "foreign")
        compare(findChild(bar, "probeSearch").width, bar.width, "the search takes its own line")
        menu.close()
    }
}
