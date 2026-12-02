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
    Component { id: heroComponent; DeviceHero { width: 1000 } }
    Component { id: connectedComponent; DeviceConnectedNow { width: 800 } }
    readonly property var catalog: ({ can_review: true, profile_folder: "Chilpa", device_picture: "", device_picture_version: 0,
        profiles: [{ id: "p", name: "M21 microSD", connected: true, detail: "FiiO M21 · SanDisk microSD", folder: "Chilpa", kind: "player" }],
        destinations: [{ id: "usb/1", name: "FiiO M21 · SanDisk microSD", player: "FiiO M21", storage: "SanDisk microSD", capacity: "238.5 GiB", available: "57.0 GiB",
            detail: "57.0 GiB available of 238.5 GiB", writable: true, kind: "player", profile: "p" }] })
    function texts(item) { return Array.from(item.children).map(child => child.text).filter(text => text !== undefined) }
    readonly property var space: ({ capacity: 1000, available: 400, "this": 300, other: 200, foreign: 100, complete: true, capacity_text: "1000 B", available_text: "400 B",
        this_text: "300 B", other_text: "200 B", foreign_text: "100 B", labels: { "this": "This Chilpa", other: "Other Chilpa", foreign: "Not from Chilpa", free: "Free" } })
    function init() {
        ThemeModel.palette = {"surface.window":"#1b1e20","surface.panel":"#232629","text.primary":"#fcfcfc","text.secondary":"#a1a9b1","text.tertiary":"#6e767e","stroke.hairline":"#34373a","fill.field":"#2b2e30","state.selected":"#34373a","state.stripe":"#212426","row.selected":"#3d2225","accent":"#d8323a","text.onAccent":"#ffffff","status.negative":"#e5606d","status.positive":"#27ae60","overlay.button":"#202020","overlay.ink":"#f0f0f0"}
        ThemeModel.rev++
        SystemDialogs.asked = []
        DeviceSync.lastAction = []
    }
    // How many items with this name are drawn: findChild stops at the first one.
    function shownCount(root, name) {
        let count = 0
        const walk = item => {
            if (!item) return
            if (item.objectName === name && item.visible) count++
            for (const kid of item.children || []) walk(kid)
        }
        walk(root)
        return count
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
    function test_layout_and_reload_take_the_keyboard_and_say_what_they_are() {
        const bar = make(barComponent, { grid: false })
        const grid = findChild(bar, "probeGrid"), list = findChild(bar, "probeList"), reload = findChild(bar, "probeReload"), search = findChild(bar, "probeSearch")
        for (const button of [grid, list, reload]) {
            verify(button.activeFocusOnTab, button.objectName + " is in the Tab order")
            compare(button.Accessible.role, Accessible.Button)
            verify(button.Accessible.name !== "", button.objectName + " has a name")
        }
        compare(grid.Accessible.name, "Show as a grid")
        compare(reload.Accessible.name, "Read the player again")
        verify(grid.Accessible.checkable && list.Accessible.checkable)
        verify(!reload.Accessible.checkable)
        verify(!grid.Accessible.checked)
        verify(list.Accessible.checked)
        bar.grid = true
        verify(grid.Accessible.checked)
        verify(!list.Accessible.checked)
        const layout = spy(bar, "layoutAsked"), again = spy(bar, "reloadAsked")
        grid.forceActiveFocus()
        verify(grid.activeFocus)
        keyClick(Qt.Key_Tab)
        verify(list.activeFocus, "Tab goes from grid to list")
        keyClick(Qt.Key_Space)
        compare(layout.count, 1)
        compare(layout.signalArguments[0][0], false)
        keyClick(Qt.Key_Return)
        compare(layout.count, 2)
        bar.grid = false
        grid.Accessible.toggleAction()
        compare(layout.count, 3)
        compare(layout.signalArguments[2][0], true)
        keyClick(Qt.Key_Tab)
        verify(search.editing, "Tab goes on to the search")
        keyClick(Qt.Key_Tab)
        verify(reload.activeFocus, "Tab reaches Reload")
        keyClick(Qt.Key_Space)
        compare(again.count, 1)
        keyClick(Qt.Key_Enter)
        compare(again.count, 2)
        reload.Accessible.pressAction()
        compare(again.count, 3)
        bar.busy = true
        verify(!grid.enabled && !list.enabled && !reload.enabled)
    }
    function test_the_search_has_an_accessible_name() {
        const bar = make(barComponent)
        compare(findChild(bar, "probeSearch").Accessible.name, "Search the player…")
    }
    function test_a_bar_narrower_than_its_filters_lets_the_origin_box_wrap() {
        const bar = make(barComponent, { width: 1100, filters: [{value:"all",text:"All"},{value:"this",text:"From this Chilpa"},{value:"other",text:"From other Chilpa instance"},{value:"foreign",text:"Not from Chilpa"}], filter: "all" })
        for (const width of [360, 420, 520, 640]) {
            bar.width = width
            wait(50) // a Flow lays out on the next polish
            const origins = findChild(bar, "probeOrigin_all").parent.parent, box = origins.parent
            verify(box.height >= origins.height, "the box is as tall as its wrapped tabs at " + width)
            const at = box.mapToItem(bar, 0, 0)
            verify(at.y + box.height <= bar.implicitHeight + 0.5, "the bar holds the box at " + width)
            for (const other of [findChild(bar, "probeSearch"), findChild(bar, "probeGrid"), findChild(bar, "probeView_albums")]) {
                const a = other.mapToItem(bar, 0, 0)
                const sameLine = a.y < at.y + box.height && a.y + other.height > at.y
                const overlapsX = a.x < at.x + box.width && a.x + other.width > at.x
                verify(!(sameLine && overlapsX), other.objectName + " does not overlap the origin box at " + width)
            }
        }
        bar.width = 360
        tryVerify(() => findChild(bar, "probeOrigin_foreign").y > 0, 1000, "the origin words wrap in a bar narrower than them")
        verify(findChild(bar, "probeOrigin_all").parent.parent.parent.height > Metrics.fieldHeight, "and the box grows past a field's height")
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
        // Reading again stays on the line of grid or list, before the search, also for Tab.
        const reload = findChild(bar, "probeReload"), list = findChild(bar, "probeList"), search = findChild(bar, "probeSearch")
        verify(reload.visible)
        const line = item => item.mapToItem(bar, 0, item.height / 2).y
        fuzzyCompare(line(reload), line(list), 1, "reload beside grid or list")
        verify(line(search) > line(reload) + 1, "the search under them")
        compare(shownCount(bar, "probeReload"), 1, "one reload on screen")
        list.forceActiveFocus()
        keyClick(Qt.Key_Tab)
        verify(reload.activeFocus, "Tab reaches reload before the search")
        bar.narrow = false
        wait(20)
        const wide = findChild(bar, "probeReload")
        verify(wide.visible && wide.mapToItem(bar, 0, 0).x > search.mapToItem(bar, 0, 0).x, "a wide bar keeps reload after the search")
    }
    function test_hero_names_the_player_its_profile_and_its_space() {
        const hero = make(heroComponent, { document: test.catalog, status: { profile: "p", destination: "usb/1", plan: "" }, device: { loaded: true, kind: "player", space: test.space } })
        compare(findChild(hero, "deviceHeroName").text, "FiiO M21")
        const facts = findChild(hero, "deviceHeroFacts")
        verify(facts.visible)
        verify(texts(facts).includes("SanDisk microSD · 238.5 GiB"))
        verify(texts(facts).includes("Player over USB · Connected"))
        verify(findChild(hero, "deviceHeroCapacity").visible)
        compare(findChild(hero, "deviceHeroCapacity").freeText, "400 B free")
        verify(!findChild(hero, "deviceHeroArt").dim)
        verify(findChild(hero, "deviceHeroArt").editable)
        hero.document = Object.assign({}, test.catalog, { can_review: false })
        hero.status = { profile: "p", destination: "", error: { message: "KDE's MTP service (used by Dolphin) is holding FiiO M21.", release: { holder: { kind: "kde" } } } }
        hero.device = { loaded: false, kind: "player" }
        compare(findChild(hero, "deviceHeroName").text, "M21 microSD", "without the player the profile names it")
        verify(findChild(hero, "deviceHeroArt").dim)
        verify(texts(findChild(hero, "deviceHeroFacts")).includes("Player over USB · Held by another program"))
        verify(!findChild(hero, "deviceHeroCapacity").visible)
        hero.document = test.catalog
        hero.status = { profile: "p", destination: "usb/1", plan: "t", copy_bytes: 100, removal_bytes: 0, copy_bytes_text: "100 B", available_after: 300, available_after_text: "300 B free after sync" }
        hero.device = { loaded: true, kind: "player", space: test.space }
        compare(findChild(hero, "deviceHeroCapacity").freeText, "300 B free after sync")
        compare(findChild(hero, "deviceHeroCapacity").adding, 100)
        hero.document = Object.assign({}, test.catalog, { device_picture: "file:///data/device-sync/pictures/p.jpg", device_picture_version: 7 })
        compare(findChild(hero, "deviceHeroArt").picture, "file:///data/device-sync/pictures/p.jpg?v=7")
        hero.narrow = true
        verify(findChild(hero, "deviceHeroLine").visible)
        verify(!findChild(hero, "deviceHeroFacts").visible)
        compare(findChild(hero, "deviceHeroArt").width, DeviceLayout.artCompactWidth)
    }
    // A picture saved during a sync would fail over it: the menu and its button wait for the task.
    function test_the_picture_waits_for_a_task_that_runs() {
        const hero = make(heroComponent, { document: test.catalog, status: { profile: "p", destination: "usb/1", plan: "" }, device: { loaded: true, kind: "player", space: test.space } })
        const art = findChild(hero, "deviceHeroArt"), menu = findChild(art, "devicePictureMenu"), button = findChild(art, "devicePictureButton")
        verify(art.editable)
        art.openAtCenter()
        tryVerify(() => menu.opened)
        hero.busy = true
        verify(!art.editable, "no picture menu while a task runs")
        tryVerify(() => !menu.opened, 1000, "an open menu closes")
        verify(!art.activeFocusOnTab)
        art.forceActiveFocus()
        mouseMove(art, art.width / 2, art.height / 2)
        wait(20)
        verify(!button.visible, "no button over the drawing")
        art.openAtCenter()
        mouseClick(art, art.width / 2, art.height / 2, Qt.RightButton)
        verify(!menu.opened)
        hero.busy = false
        verify(art.editable)
        tryVerify(() => button.visible)
    }
    function test_hero_says_what_a_folder_is_by_where_it_lives() {
        const folder = Object.assign({}, test.catalog, { profiles: [{ id: "p", name: "Backup", connected: true, folder: "Chilpa", kind: "folder" }],
            destinations: [{ id: "mounted", name: "Backup", player: "", storage: "", capacity: "", writable: true, kind: "folder", profile: "p" }] })
        const hero = make(heroComponent, { document: folder, status: { profile: "p", destination: "mounted" }, device: { loaded: true, kind: "folder", space: test.space } })
        verify(texts(findChild(hero, "deviceHeroFacts")).includes("Folder on this computer · Connected"))
        hero.document = Object.assign({}, folder, { destinations: [{ id: "volume:card", name: "Card", player: "Card", storage: "Memory card", capacity: "59 GiB", writable: true, kind: "card", profile: "p" }] })
        hero.status = { profile: "p", destination: "volume:card" }
        verify(texts(findChild(hero, "deviceHeroFacts")).includes("Folder on a memory card · Connected"))
        compare(findChild(hero, "deviceHeroName").text, "Card")
        hero.device = { loaded: true, kind: "card", space: test.space }
        verify(texts(findChild(hero, "deviceHeroFacts")).includes("Memory card · Connected"))
    }
    function test_hero_survives_empty_and_extreme_values() {
        const hero = make(heroComponent, { width: 300, narrow: true })
        compare(findChild(hero, "deviceHeroName").text, "Player", "an unknown player is never blank")
        verify(!texts(findChild(hero, "deviceHeroFacts")).includes(""), "no fact with an empty value")
        verify(!texts(findChild(hero, "deviceHeroFacts")).includes("Profile"), "no profile row without a profile")
        compare(findChild(hero, "deviceHeroArt").kind, "player")
        verify(!findChild(hero, "deviceHeroCapacity").visible)
        verify(findChild(hero, "deviceHeroArt").dim)
        verify(!findChild(hero, "deviceHeroArt").editable)
        compare(findChild(hero, "deviceHeroArt").picture, "")
        hero.document = Object.assign({}, test.catalog, { destinations: [{ id: "usb/1", name: "Card", player: "", storage: "Memory card", capacity: "", writable: true, kind: "card", profile: "p" }] })
        hero.status = { profile: "p", destination: "usb/1" }
        compare(findChild(hero, "deviceHeroName").text, "M21 microSD", "an unnamed player takes the profile name")
        hero.document = Object.assign({}, test.catalog, { profiles: [{ id: "p", name: "", kind: "card" }], destinations: [{ id: "usb/1", name: "", player: "", storage: "", capacity: "", writable: true, kind: "card", profile: "p" }] })
        compare(findChild(hero, "deviceHeroName").text, "Player", "nothing known still names the player")
        compare(findChild(hero, "deviceHeroArt").kind, "card", "the art follows the profile kind when the device does not say")
        hero.document = test.catalog
        hero.device = { loaded: true, kind: "player", space: {} }
        compare(findChild(hero, "deviceHeroCapacity").freeText, "", "no free text without the number")
        hero.status = { profile: "p", destination: "usb/1", plan: "t", copy_bytes: 10, removal_bytes: 500, available_after: 0, available_after_text: "none" }
        hero.device = { loaded: true, kind: "player", space: { capacity: 0 } }
        compare(findChild(hero, "deviceHeroCapacity").adding, 0, "removals larger than copies never go negative")
        hero.status = { profile: "p", destination: "usb/1", plan: "t", copy_bytes: 9e15, removal_bytes: 0, available_after: 0, available_after_text: "none" }
        verify(findChild(hero, "deviceHeroCapacity").low)
        hero.width = 100
        verify(findChild(hero, "deviceHeroName").width >= 0)
        hero.document = Object.assign({}, test.catalog, { profiles: [{ id: "p", name: "A very long profile name ".repeat(20), kind: "player" }] })
        verify(findChild(hero, "deviceHeroLine").width <= hero.width)
    }
    function test_connected_storages_switch_profiles_use_one_or_add_one() {
        const list = make(connectedComponent, { current: "p", profiles: [{ id: "p", name: "M21" }, { id: "car", name: "Car SD" }],
            rows: [{ id: "volume:car", name: "Car SD · Memory card", player: "Car SD", storage: "Memory card", detail: "21 GiB available of 59 GiB", writable: true, profile: "car" },
                   { id: "volume:usb", name: "USB drive · Memory card", player: "USB drive", storage: "Memory card", detail: "", writable: true, profile: "" },
                   { id: "usb/2", name: "FiiO M21 · Internal", player: "FiiO M21", storage: "Internal", detail: "", writable: true, profile: "p" }] })
        const profile = spy(list, "profileAsked"), destination = spy(list, "destinationAsked"), add = spy(list, "addAsked")
        compare(findChild(list, "deviceConnectedAction_0").text, "Switch to Car SD")
        compare(findChild(list, "deviceConnectedAction_1").text, "Add as storage")
        compare(findChild(list, "deviceConnectedAction_2").text, "Use this storage")
        mouseClick(findChild(list, "deviceConnectedAction_0"))
        compare(profile.signalArguments[0][0], "car")
        mouseClick(findChild(list, "deviceConnectedAction_1"))
        compare(add.signalArguments[0][0], "volume:usb")
        mouseClick(findChild(list, "deviceConnectedAction_2"))
        compare(destination.signalArguments[0][0], "usb/2")
    }
    function test_connected_storages_disable_while_busy_or_read_only_and_say_who() {
        const list = make(connectedComponent, { current: "p", profiles: [{ id: "p", name: "M21" }],
            rows: [{ id: "usb/2", name: "FiiO M21 · Internal", player: "FiiO M21", storage: "Internal", detail: "", writable: true, profile: "p" },
                   { id: "volume:ro", name: "Locked", player: "Locked", storage: "Card", detail: "", writable: false, profile: "" }] })
        const destination = spy(list, "destinationAsked"), add = spy(list, "addAsked")
        const first = findChild(list, "deviceConnectedAction_0"), second = findChild(list, "deviceConnectedAction_1")
        verify(first.enabled)
        verify(!second.enabled, "a read-only storage cannot be added")
        compare(first.Accessible.name, "Use this storage: FiiO M21")
        list.busy = true
        verify(!first.enabled)
        mouseClick(first)
        compare(destination.count, 0)
        compare(add.count, 0)
        list.rows = []
        verify(findChild(list, "deviceConnectedAction_0") === null)
        verify(!list.visible)
        compare(list.height, 0)
    }
}
