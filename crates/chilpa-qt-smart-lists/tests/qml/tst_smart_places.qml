import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import app.chilpa.playlists
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Patterns"
import "../../qml/Screens"
import "../../qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"

// Where smart playlists are met: their page runs the rules once per visit,
// the block above the playlists runs none, and the questions their menus ask
// are loaded only when asked.
TestCase {
    id: test
    name: "SmartPlaces"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    Component { id: pageOf; SmartPlaylistScreen { width: 1100; height: 800; listId: 3 } }
    Component { id: weeklyOf; SmartPlaylistScreen { width: 1100; height: 800; listId: -1 } }
    Component { id: weeklyCard; PlaylistCard {
        objectName: "weeklyCard"
        name: parent?.list.name || ""
        covers: parent?.list.covers || []
        origin: ({ chilpa: true })
        detail: I18n.trCount("{} track", "{} tracks", parent?.list.count || 0, I18n.rev)
        hasMenu: false
        onActivated: parent.open()
        onPlayed: parent.play()
    } }
    Component { id: shelfOf; WeeklyShelf { card: weeklyCard; width: 1000; entry: ({ title: "Playlists of the week" }) } }
    Component { id: hostOf; SmartListsHost {} }
    Component { id: blockOf; SmartListBlock { width: 240 } }
    Component { id: sidebarOf; SidebarPlaylists { width: 240; height: 600 } }
    Component { id: flyoutOf; PlaylistsFlyout {} }
    Component { id: routedOf; Item { property int routeId: 3; SmartPlaylistScreen { objectName: "routed"; width: 1100; height: 800 } } }

    readonly property var evening: ({ id: 3, name: "Evening", description: "", visible: true, mode: "All of these", rules: ["Genre is Jazz", "Year is 1960"], bounds: ["Artist: A to Z"], error: "" })
    readonly property var tucked: ({ id: 4, name: "Tucked", description: "", visible: false, mode: "", rules: [], bounds: [], error: "" })

    function init() {
        SmartLists.asked = []
        SmartLists.lists = []
        SmartLists.library.away = false
        SmartLists.page = ""
        SmartLists.loading = false
        Navigation.went = []
        Mixtapes.reset()
    }
    function cleanup() { Prefs.collectionsOn = false }

    function test_a_page_runs_its_rules_once_and_says_what_chose_them() {
        const page = createTemporaryObject(pageOf, test)
        compare(SmartLists.asked, ["open:3"])
        SmartLists.page = JSON.stringify(Object.assign({ at: 1796003924, count: 2, matched: 2, duration_ms: 1000, empty: "", covers: [] }, evening))
        const hero = findChild(page, "smartHero")
        compare(hero.name, "Evening")
        verify(hero.description.indexOf("Genre is Jazz · Year is 1960") >= 0)
        verify(hero.meta.indexOf("Evaluated") >= 0)
        verify(!findChild(page, "smartNothing").visible)
        // The library changing under an open page runs nothing.
        Library.contentRev++
        compare(SmartLists.asked, ["open:3"])
        findChild(page, "playlistPlay").clicked()
        findChild(page, "smartRefresh").clicked()
        compare(SmartLists.asked, ["open:3", "play:3", "refresh"])
        const visit = page.visit
        page.destroy()
        tryVerify(() => SmartLists.asked.indexOf("leave:" + visit) >= 0)
    }

    function test_a_page_shows_its_title_once_its_rules_ran() {
        const page = createTemporaryObject(pageOf, test)
        const model = findChild(page, "smartTracks"), rows = page.scrollView
        waitForRendering(page)
        for (let i = 0; i < 60; ++i) model.append({ rowKind: 0, title: "Track " + i, artist: "", album: "", missing: false })
        SmartLists.page = JSON.stringify(Object.assign({ at: 1, count: 60, matched: 60, duration_ms: 1000, empty: "", covers: [] }, evening))
        const hero = findChild(page, "smartHero")
        tryVerify(() => rows.contentHeight > rows.height)
        wait(100)
        tryVerify(() => hero.mapToItem(page, 0, 0).y >= 0, 1000, "the title is in sight")
        // Someone reading further down is not taken back up by a new header.
        rows.contentY += 300
        const place = hero.mapToItem(page, 0, 0).y
        SmartLists.page = JSON.stringify(Object.assign({ at: 2, count: 60, matched: 60, duration_ms: 1000, empty: "", covers: [] }, evening, { description: "one\ntwo\nthree" }))
        wait(100)
        verify(hero.mapToItem(page, 0, 0).y < 0, "still down, from " + place)
    }

    function test_a_page_being_left_does_not_follow_the_window() {
        const host = createTemporaryObject(routedOf, test)
        compare(SmartLists.asked, ["open:3"])
        const before = Navigation.routeId
        Navigation.routeId = 7
        compare(SmartLists.asked, ["open:3"])
        Navigation.routeId = before
    }

    function test_the_playlists_keep_their_rows_under_the_block() {
        const before = Playlists.catalog
        SmartLists.lists = [evening]
        SmartLists.rev++
        Playlists.catalog = { folders: [], playlists: [{ id: 12, name: "Road", source: "", provider: "", mixed: false, visible_sidebar: true, track_count: 4, artwork_path: "", covers: [], custom_position: 0, updated_at: 1 }] }
        const flyout = createTemporaryObject(flyoutOf, test)
        flyout.open()
        const rows = findChild(flyout.contentItem, "sidebarPlaylistList")
        tryVerify(() => findChild(flyout.contentItem, "smartListRow") !== null)
        tryVerify(() => rows.count > 0 && rows.height >= Metrics.playlistRowHeight - 1)
        flyout.close()
        Playlists.catalog = before
    }

    SignalSpy { id: saving; target: SmartLists; signalName: "freezeAsked" }
    function test_a_page_is_saved_from_a_button_in_sight() {
        saving.clear()
        const page = createTemporaryObject(pageOf, test)
        const save = findChild(page, "smartSave")
        verify(!save.enabled, "nothing to save yet")
        SmartLists.page = JSON.stringify(Object.assign({ at: 1, count: 2, matched: 2, duration_ms: 1000, empty: "", covers: [] }, evening))
        verify(save.visible && save.enabled)
        compare(save.glyph, Lucide.save)
        save.clicked()
        compare([saving.signalArguments[0][0], saving.signalArguments[0][1]], [3, "Evening"])
    }

    function test_a_list_of_the_week_can_be_saved_and_not_edited() {
        saving.clear()
        const page = createTemporaryObject(weeklyOf, test)
        compare(SmartLists.asked, ["open:-1"])
        SmartLists.page = JSON.stringify({ id: -1, weekly: true, name: "Never played", description: "", visible: false, mode: "", rules: [], bounds: ["Random"], error: "", count: 2, matched: 2, duration_ms: 1000, empty: "", covers: [] })
        verify(!findChild(page, "smartRefresh").visible && !findChild(page, "smartEdit").visible)
        verify(findChild(page, "smartHint").text.indexOf("Monday") >= 0)
        compare(findChild(page, "smartHero").description, "Random", "it does not claim to be the whole library")
        findChild(page, "smartSave").clicked()
        compare([saving.signalArguments[0][0], saving.signalArguments[0][1]], [-1, "Never played"])
    }

    function test_the_shelf_of_the_week_asks_once_a_visit() {
        SmartLists.weekly = ""
        const shelf = createTemporaryObject(shelfOf, test)
        shelf.visible = false
        SmartLists.weekly = JSON.stringify([{ id: -1, name: "Never played", count: 200, covers: [] }])
        shelf.visible = true
        compare(SmartLists.asked, ["weekly"], "its own answer is no visit")
        shelf.visible = false
        shelf.visible = true
        compare(SmartLists.asked, ["weekly", "weekly"])
    }

    function test_the_shelf_of_the_week_opens_and_plays_its_lists() {
        SmartLists.weekly = ""
        const shelf = createTemporaryObject(shelfOf, test)
        verify(!shelf.ready, "it waits for its lists")
        compare(SmartLists.asked, ["weekly"])
        SmartLists.weekly = JSON.stringify([{ id: -1, name: "Never played", count: 200, covers: [] }, { id: -2, name: "Most played", count: 1, covers: [] }])
        verify(shelf.ready && shelf.shown)
        const card = findChild(shelf, "weeklyCard")
        compare([card.name, card.detail], ["Never played", "200 tracks"])
        card.activated()
        compare([Navigation.page, Navigation.selectedId], ["smartPlaylist", -1])
        card.played()
        compare(SmartLists.asked, ["weekly", "play:-1"])
        SmartLists.weekly = "[]"
        verify(shelf.ready && !shelf.shown, "with nothing there is no shelf")
    }

    function test_an_empty_page_says_why() {
        const page = createTemporaryObject(pageOf, test)
        SmartLists.page = JSON.stringify(Object.assign({ at: 1, count: 0, matched: 0, duration_ms: 0, empty: "No track meets this rule", covers: [] }, evening))
        compare(findChild(page, "smartNothing").text, "No track meets this rule")
        verify(!findChild(page, "playlistPlay").visible)
        SmartLists.page = '{"id": 0}'
        compare(findChild(page, "smartNothing").text, "that list is gone")
        verify(!findChild(page, "smartRefresh").visible)
    }

    function test_the_block_shows_what_there_is_and_runs_nothing() {
        const block = createTemporaryObject(blockOf, test)
        verify(!block.visible, "no lists, no block")
        SmartLists.lists = [evening, tucked]
        SmartLists.rev++
        verify(block.visible)
        compare(block.shown.map(list => list.name), ["Evening"])
        block.everything = true
        compare(block.shown.length, 2)
        block.query = "tuck"
        compare(block.shown.map(list => list.name), ["Tucked"])
        compare(SmartLists.asked, [])
    }

    function test_the_sidebar_has_them_once_the_library_is_upgraded() {
        SmartLists.lists = [evening]
        SmartLists.library.away = true
        const sidebar = createTemporaryObject(sidebarOf, test)
        waitForRendering(sidebar)
        compare(findChild(sidebar, "smartListRow"), null)
        SmartLists.library.away = false
        Library.rev++
        tryVerify(() => findChild(sidebar, "smartListRow") !== null, 2000, "read again with the library")
        // A scan moves the library too: the same lists keep their rows.
        const row = findChild(sidebar, "smartListRow")
        Library.rev++
        wait(20)
        compare(findChild(sidebar, "smartListRow"), row)
    }

    function test_the_sidebar_opens_one_and_its_menu_acts_on_it() {
        SmartLists.lists = [evening]
        SmartLists.rev++
        const sidebar = createTemporaryObject(sidebarOf, test)
        tryVerify(() => findChild(sidebar, "smartListRow") !== null)
        const row = findChild(sidebar, "smartListRow")
        mouseClick(row, 40, row.height / 2)
        compare(Navigation.page, "smartPlaylist")
        compare(Navigation.selectedId, 3)
        mouseClick(row, 40, row.height / 2, Qt.RightButton)
        const block = findChild(sidebar, "smartListBlock")
        const menu = findChild(sidebar, "smartListMenu")
        tryCompare(menu, "opened", true)
        const acts = menu.entries.map(entry => entry.act)
        menu.chosen(acts.indexOf("shuffle"))
        menu.chosen(acts.indexOf("visible"))
        menu.chosen(acts.indexOf("down"))
        compare(SmartLists.asked, ["shuffle:3", "visible:3:false", "move:3:1"])
        menu.close()
    }

    function test_the_host_loads_each_piece_when_it_is_asked_for() {
        const host = createTemporaryObject(hostOf, test)
        const editor = findChild(host, "smartEditorLoader")
        verify(!editor.active, "a window without smart playlists builds no editor")
        SmartLists.editAsked(0, "")
        tryVerify(() => editor.item && editor.item.opened)
        editor.item.saved(9)
        compare(Navigation.page, "smartPlaylist")
        compare(Navigation.selectedId, 9)
        editor.item.close()
        SmartLists.removed(9)
        compare(Navigation.went, ["forgot", "smartPlaylist", 9])
        SmartLists.frozen('{"id": 21, "error": ""}')
        compare(Navigation.page, "playlist")
        compare(Navigation.selectedId, 21)
    }

    Component { id: menuOf; SmartListMenu {} }
    function acts(menu) { return menu.entries.map(entry => entry.act || "") }
    function test_a_smart_playlist_goes_to_a_collection_from_its_menu() {
        const menu = createTemporaryObject(menuOf, test)
        menu.show(evening, 0, 0)
        const off = acts(menu)
        verify(!off.includes("collect"))
        menu.close()
        Prefs.collectionsOn = true
        menu.show(evening, 0, 0)
        const at = acts(menu).indexOf("collect")
        compare([acts(menu)[at - 1], menu.entries[at].text, menu.entries[at].glyph], ["queue", "Add to collection…", Icons.stack2])
        compare(acts(menu).filter(act => act !== "collect"), off, "nothing else moved")
        menu.chosen(at)
        compare(Mixtapes.noted, ["ask:smart:[3]"])
        compare(SmartLists.asked, [])
        menu.close()
    }

    function test_a_smart_playlist_goes_to_a_collection_from_its_page() {
        const page = createTemporaryObject(pageOf, test)
        SmartLists.page = JSON.stringify(Object.assign({ at: 1, count: 2, matched: 2, duration_ms: 1000, empty: "", covers: [] }, evening))
        const menu = page.data.find(child => child instanceof QueueMenu)
        const queueing = JSON.parse(menu.model.menuJson(-1)).map(entry => entry.act || "")
        menu.show(0, 0)
        const off = acts(menu)
        compare(off, queueing.concat(["", "export", "exportPlain", "", "delete"]))
        menu.close()
        Prefs.collectionsOn = true
        menu.show(0, 0)
        compare(acts(menu), queueing.concat(["collect"], off.slice(queueing.length)), "after those that queue, and nothing else moved")
        const deleting = createTemporaryObject(deletingOf, test)
        menu.actionChosen(menu.entries[acts(menu).indexOf("collect")])
        compare(Mixtapes.noted, ["ask:smart:[3]"])
        compare(deleting.count, 0)
        menu.actionChosen(menu.entries[acts(menu).indexOf("delete")])
        compare(deleting.count, 1)
        // The week's are made again on Monday: nothing keeps them.
        const weekly = createTemporaryObject(weeklyOf, test)
        const theirs = weekly.data.find(child => child instanceof QueueMenu)
        compare([theirs.beside.length, theirs.extras.length], [0, 0])
    }
    Component { id: deletingOf; SignalSpy { target: SmartLists; signalName: "deleteAsked" } }
}
