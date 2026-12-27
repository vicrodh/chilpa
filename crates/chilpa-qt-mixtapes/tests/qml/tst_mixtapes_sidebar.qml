import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import app.chilpa.playlists
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Components"
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Screens"

// The collections in the sidebar, for whoever asked for them there: which
// ones, the open one, what its menu does, and that nothing is read before.
TestCase {
    id: test
    name: "MixtapesSidebar"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    Component { id: sidebarOf; SidebarPlaylists { width: 212; height: 600 } }
    Component { id: flyoutOf; PlaylistsFlyout {} }
    Component { id: pageOf; MixtapesScreen { width: 1100; height: 800 } }
    Component { id: menuOf; MixtapeMenu {} }
    readonly property var before: Playlists.catalog
    readonly property var road: Mixtapes.mixtape(1, "Road", { count: 7 })
    readonly property var tucked: Mixtapes.mixtape(2, "Tucked", { visible: false })
    readonly property var cafe: Mixtapes.mixtape(3, "Café de noche")

    function init() {
        Mixtapes.reset()
        SettingsModel.preferences = ({})
        SmartLists.lists = []
        SmartLists.rev++
        Playlists.catalog = { folders: [], playlists: [{ id: 12, name: "Late", source: "", provider: "", mixed: false, visible_sidebar: true, track_count: 4, artwork_path: "", covers: [], custom_position: 0, updated_at: 1 }] }
        Navigation.page = ""
        Navigation.screen = "source"
        Navigation.routeId = 0
        Prefs.collectionsOn = true
        Prefs.collectionsInSidebar = true
    }
    function cleanup() {
        Prefs.collectionsOn = false
        Prefs.collectionsInSidebar = false
        Navigation.screen = "source"
        Navigation.routeId = 0
        Playlists.catalog = before
    }
    function sidebarWith(lists) {
        Mixtapes.keep(lists)
        Mixtapes.tally.catalog = 0
        const sidebar = createTemporaryObject(sidebarOf, test)
        waitForRendering(sidebar)
        return sidebar
    }
    function rows(sidebar) {
        const view = findChild(sidebar, "mixtapeRows"), found = []
        for (let at = 0; view && at < view.count; at++) if (view.itemAtIndex(at)) found.push(view.itemAtIndex(at))
        return found
    }
    function names(sidebar) { return rows(sidebar).map(row => row.name) }

    function test_the_section_is_off_until_asked_for() {
        Prefs.collectionsInSidebar = false
        const sidebar = sidebarWith([road]), list = findChild(sidebar, "sidebarPlaylistList")
        const place = list.y
        verify(findChild(sidebar, "sidebarMixtapes").item === null)
        Mixtapes.rev++
        Prefs.rev++
        wait(20)
        compare([Mixtapes.tally.catalog, sidebar.smartHeight, findChild(sidebar, "mixtapeBlock")], [0, 0, null], "nothing is read or takes room")
        Prefs.collectionsInSidebar = true
        tryVerify(() => names(sidebar).join() === "Road")
        verify(list.y > place)
        Prefs.collectionsInSidebar = false
        tryCompare(list, "y", place)
        compare(findChild(sidebar, "sidebarMixtapes").item, null)
    }

    function test_it_is_read_once_and_when_one_is_written() {
        const sidebar = sidebarWith([road])
        tryVerify(() => names(sidebar).length === 1)
        compare(Mixtapes.tally.catalog, 1)
        Library.rev++
        Prefs.rev++
        Playlists.rev++
        findChild(sidebar, "mixtapesFold").clicked()
        findChild(sidebar, "mixtapesFold").clicked()
        wait(20)
        compare(Mixtapes.tally.catalog, 1)
        Mixtapes.keep([road, cafe])
        tryVerify(() => names(sidebar).join() === "Road,Café de noche")
        compare(Mixtapes.tally.catalog, 2)
        // What could not be read leaves those there were.
        Mixtapes.unread = "it is locked"
        Mixtapes.rev++
        wait(20)
        compare(names(sidebar), ["Road", "Café de noche"])
        compare(Mixtapes.noted, [], "and nothing is asked for")
    }

    // The sidebar is there before the library is, while an update of it runs
    // under the startup's cover. Only the library says when that is over.
    function test_a_read_that_failed_is_done_again_once_the_library_changes() {
        Mixtapes.unread = "the library is not open"
        const sidebar = sidebarWith([road])
        compare([Mixtapes.tally.catalog, names(sidebar).length], [1, 0])
        Library.rev++
        compare(Mixtapes.tally.catalog, 2, "still not there")
        Mixtapes.unread = ""
        Library.rev++
        tryVerify(() => names(sidebar).join() === "Road", 1000, "it is listed")
        compare(Mixtapes.tally.catalog, 3)
        Library.rev++
        wait(20)
        compare(Mixtapes.tally.catalog, 3, "a good read is not repeated")
    }

    function test_out_of_sight_it_reads_nothing() {
        SettingsModel.keep("ui.playlists.collapsed", "true")
        const sidebar = sidebarWith([road])
        Mixtapes.rev++
        wait(20)
        compare(Mixtapes.tally.catalog, 0, "the section is folded")
        sidebar.fold(false)
        tryVerify(() => names(sidebar).length === 1)
        compare(Mixtapes.tally.catalog, 1)
    }

    function test_the_open_collection_is_marked() {
        const sidebar = sidebarWith([road, cafe])
        tryVerify(() => rows(sidebar).length === 2)
        const marked = () => rows(sidebar).map(row => row.active)
        compare(marked(), [false, false])
        Navigation.routeId = 3
        compare(marked(), [false, false], "a page of something else with its number")
        Navigation.screen = "collection"
        compare(marked(), [false, true])
        Navigation.routeId = 1
        compare(marked(), [true, false])
        Navigation.screen = "collections"
        compare(marked(), [false, false])
    }

    function test_a_hidden_collection_stays_in_the_page() {
        const sidebar = sidebarWith([road, tucked])
        tryVerify(() => rows(sidebar).length > 0)
        compare(names(sidebar), ["Road"])
        const page = createTemporaryObject(pageOf, test)
        compare(page.shown.map(one => one.name), ["Road", "Tucked"])
        Mixtapes.keep([Object.assign({}, road, { visible: false }), tucked])
        tryVerify(() => !findChild(sidebar, "sidebarMixtapes").showing)
        compare(sidebar.smartHeight, 0, "with all of them hidden there is no block")
        compare(page.shown.length, 2)
    }

    function test_none_takes_no_room() {
        const sidebar = sidebarWith([])
        verify(!findChild(sidebar, "mixtapeBlock").visible)
        compare(sidebar.smartHeight, 0)
        Prefs.collectionsInSidebar = false
        const list = findChild(sidebar, "sidebarPlaylistList"), place = list.y
        Prefs.collectionsInSidebar = true
        wait(20)
        compare(list.y, place)
    }

    function test_the_filter_is_the_one_of_the_playlists() {
        const sidebar = sidebarWith([road, tucked, cafe]), field = findChild(sidebar, "sidebarMixtapes")
        tryVerify(() => rows(sidebar).length === 2)
        field.query = "noche CAFE"
        tryVerify(() => names(sidebar).join() === "Café de noche", 1000, "each word, whatever its accents")
        field.query = "tuck"
        tryVerify(() => !field.showing)
        field.query = "  "
        tryVerify(() => names(sidebar).length === 2)
    }

    function test_it_folds_and_stays_so() {
        const sidebar = sidebarWith([road, cafe]), fold = findChild(sidebar, "mixtapesFold"), open = sidebar.smartHeight
        fold.clicked()
        compare([fold.glyph, SettingsModel.kept("ui.collections.sidebarCollapsed")], [Icons.chevronRight, "true"])
        tryVerify(() => sidebar.smartHeight < open - Metrics.playlistRowHeight && findChild(sidebar, "sidebarMixtapes").showing)
        fold.clicked()
        compare([fold.glyph, SettingsModel.kept("ui.collections.sidebarCollapsed")], [Icons.chevronDown, "false"])
        tryCompare(sidebar, "smartHeight", open)
    }

    function test_many_scroll_and_leave_the_others_their_room() {
        SmartLists.lists = Array.from({ length: 12 }, (_, at) => ({ id: at + 1, name: "Smart " + at, description: "", visible: true, mode: "", rules: [], bounds: [], error: "" }))
        SmartLists.rev++
        const sidebar = sidebarWith(Array.from({ length: 40 }, (_, at) => Mixtapes.mixtape(at + 1, "Number " + at)))
        const view = findChild(sidebar, "mixtapeRows"), smart = findChild(sidebar, "smartListBlock"), list = findChild(sidebar, "sidebarPlaylistList")
        tryVerify(() => view.count === 40 && view.contentHeight > view.height && view.interactive)
        verify(view.height <= Metrics.playlistRowHeight * 6)
        const top = item => item.mapToItem(sidebar, 0, 0).y
        verify(top(smart) >= top(view) + view.height, "one block after the other")
        verify(top(list) >= top(smart) + smart.height)
        verify(list.height >= Metrics.playlistRowHeight * 3, "the playlists keep " + list.height)
        // A change keeps the place and the rows.
        view.contentY = 200
        const row = view.itemAtIndex(8)
        Mixtapes.change(JSON.stringify({ do: "edit", id: 9, name: "Renamed", description: "" }))
        tryCompare(row, "name", "Renamed")
        compare([view.contentY, view.itemAtIndex(8)], [200, row])
    }

    // A small window: the pages above scroll, and each list keeps a row.
    function test_in_a_small_window_the_playlists_are_still_there_data() { return [{ tag: "alone", smart: 0 }, { tag: "with smart playlists", smart: 9 }] }
    function test_in_a_small_window_the_playlists_are_still_there(data) {
        SmartLists.lists = Array.from({ length: data.smart }, (_, at) => ({ id: at + 1, name: "Smart " + at, description: "", visible: true, mode: "", rules: [], bounds: [], error: "" }))
        SmartLists.rev++
        // The window gives it no less than it says it needs (Sidebar.qml).
        const sidebar = sidebarWith(Array.from({ length: 9 }, (_, at) => Mixtapes.mixtape(at + 1, "Number " + at)))
        const list = findChild(sidebar, "sidebarPlaylistList"), least = sidebar.least
        for (let height = least; height <= least + 400; height += 8) {
            sidebar.height = height
            waitForPolish(test.Window.window)
            verify(list.y + list.height <= height)
            verify(list.height >= Metrics.playlistRowHeight, "at " + height + " their list has " + list.height)
            compare(findChild(sidebar, "mixtapeRows").height % Metrics.playlistRowHeight, 0, "no row is cut")
        }
        Prefs.collectionsInSidebar = false
        compare(sidebar.least, Metrics.button24 + Metrics.gap6 + Metrics.playlistFilter)
    }

    // What it needs moves the pages above, and with them the filter.
    function test_the_filter_stays_put_while_it_is_typed_in_data() { return [{ tag: "alone", smart: 0 }, { tag: "with smart playlists", smart: 3 }] }
    function test_the_filter_stays_put_while_it_is_typed_in(data) {
        SmartLists.lists = Array.from({ length: data.smart }, (_, at) => ({ id: at + 1, name: "Smart " + at, description: "", visible: true, mode: "", rules: [], bounds: [], error: "" }))
        SmartLists.rev++
        const sidebar = sidebarWith([road, cafe]), least = sidebar.least, field = Array.from(sidebar.children).find(child => child.placeholder === "Filter playlists")
        verify(least > Metrics.button24 + Metrics.gap6 + Metrics.playlistFilter)
        for (const typed of ["road", "smart", "nothing like it", ""]) {
            field.text = typed
            waitForPolish(test.Window.window)
            compare(sidebar.least, least, "with \"" + typed + "\"")
        }
        Mixtapes.keep([tucked])
        compare(sidebar.least, Metrics.button24 + Metrics.gap6 + Metrics.playlistFilter, "and those hidden need nothing")
    }

    // With a playlist or two and no smart ones, the collections take what is
    // left empty under them.
    function test_the_room_the_playlists_do_not_need_is_not_left_empty() {
        const sidebar = sidebarWith(Array.from({ length: 9 }, (_, at) => Mixtapes.mixtape(at + 1, "Number " + at)))
        const list = findChild(sidebar, "sidebarPlaylistList"), late = Playlists.catalog.playlists[0]
        const shown = () => { waitForPolish(test.Window.window); return findChild(sidebar, "mixtapeRows").height / Metrics.playlistRowHeight }
        sidebar.height = 250
        compare([shown(), list.height >= Metrics.playlistRowHeight], [4, true])
        Playlists.catalog = { folders: [], playlists: Array.from({ length: 9 }, (_, at) => Object.assign({}, late, { id: at + 20 })) }
        Playlists.rev++
        compare(shown(), 1)
        verify(list.height > Metrics.playlistRowHeight * 3)
    }

    function test_a_row_opens_and_has_the_menu_of_its_card() {
        const sidebar = sidebarWith([road, tucked, cafe])
        const opened = createTemporaryObject(spyOf, test, { target: sidebar, signalName: "playlistOpened" })
        tryVerify(() => rows(sidebar).length === 2)
        const row = rows(sidebar)[1]
        mouseClick(row, 40, row.height / 2)
        compare([Navigation.page, Navigation.selectedId, opened.count], ["collection", 3, 1])
        Navigation.page = ""
        rows(sidebar)[0].forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare([Navigation.page, Navigation.selectedId], ["collection", 1])
        mouseClick(row, 40, row.height / 2, Qt.RightButton)
        const menu = findChild(sidebar, "mixtapeMenu")
        tryCompare(menu, "opened", true)
        const entry = act => menu.entries.find(entry => entry.act === act), choose = act => menu.chosen(menu.entries.indexOf(entry(act)))
        verify(entry("up").enabled && !entry("down").enabled)
        choose("up")
        choose("visible")
        choose("play")
        compare(Mixtapes.noted.map(said => said[0] === "{" ? JSON.parse(said) : said),
            [{ id: 3, do: "move", step: -2 }, { id: 3, do: "visible", visible: false }, "play:3:[]"], "past the one that is hidden")
        menu.close()
    }
    Component { id: spyOf; SignalSpy {} }

    function test_among_those_a_filter_leaves_it_does_not_move() {
        const sidebar = sidebarWith([road, cafe])
        findChild(sidebar, "sidebarMixtapes").query = "road"
        tryVerify(() => rows(sidebar).length === 1)
        rows(sidebar)[0].menuAsked(1, 1)
        const menu = findChild(sidebar, "mixtapeMenu")
        verify(!menu.entries.some(entry => entry.act === "up"))
        menu.close()
    }

    // Hiding says something only where there is a list to be hidden from.
    function test_its_menu_hides_it_only_from_a_sidebar_that_lists_it() {
        const menu = createTemporaryObject(menuOf, test), says = () => menu.entries.filter(entry => entry.act === "visible").map(entry => entry.text)
        menu.show(road, 0, 0)
        compare(says(), ["Hide from sidebar"])
        menu.show(tucked, 0, 0)
        compare(says(), ["Show in sidebar"])
        Prefs.collectionsInSidebar = false
        menu.show(road, 0, 0)
        compare(says(), [])
        menu.close()
    }

    function test_the_flyout_lists_them_and_stays_in_the_window() {
        SmartLists.lists = Array.from({ length: 9 }, (_, at) => ({ id: at + 1, name: "Smart " + at, description: "", visible: true, mode: "", rules: [], bounds: [], error: "" }))
        SmartLists.rev++
        Mixtapes.keep(Array.from({ length: 9 }, (_, at) => Mixtapes.mixtape(at + 1, "Number " + at)))
        Mixtapes.tally.catalog = 0
        // The bar makes it as it opens it.
        const late = Playlists.catalog.playlists[0]
        Playlists.catalog = { folders: [], playlists: Array.from({ length: 9 }, (_, at) => Object.assign({}, late, { id: at + 20 })) }
        const flyout = createTemporaryObject(flyoutOf, test, { y: 260 })
        compare(Mixtapes.tally.catalog, 0, "closed, nothing is read")
        flyout.open()
        tryCompare(flyout, "opened", true)
        const rows = findChild(flyout.contentItem, "mixtapeRows"), list = findChild(flyout.contentItem, "sidebarPlaylistList")
        tryVerify(() => rows && rows.count === 9)
        waitForPolish(flyout.contentItem)
        verify(flyout.y + flyout.height <= test.height, "down to " + (flyout.y + flyout.height))
        verify(list.height >= Metrics.playlistRowHeight, "its playlists are still there: " + list.height)
        tryVerify(() => rows.itemAtIndex(0) !== null)
        rows.itemAtIndex(0).opened()
        compare([Navigation.page, Navigation.selectedId], ["collection", 1])
        tryCompare(flyout, "opened", false)
        // And so does "Open" in the menu of one.
        Navigation.page = ""
        flyout.open()
        tryCompare(flyout, "opened", true)
        const second = () => findChild(flyout.contentItem, "mixtapeRows")?.itemAtIndex(1)
        tryVerify(() => !!second())
        second().menuAsked(1, 1)
        const menu = findChild(flyout.contentItem, "mixtapeMenu")
        tryCompare(menu, "opened", true)
        menu.chosen(menu.entries.findIndex(entry => entry.act === "open"))
        compare([Navigation.page, Navigation.selectedId], ["collection", 2])
        tryCompare(flyout, "opened", false)
    }
}
