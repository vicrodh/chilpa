import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import app.chilpa.kit
import "../../../chilpa-qt/qml/Patterns"

TestCase {
    name: "SourceSidebar"
    when: windowShown
    width: 960
    height: 700
    visible: true
    QtObject {
        id: navigationRouterFixture
        property string phase: "ready"
        property int generation: 0
        property string route: "source:radio"
        signal preparingRoute()
        function request(force) { generation++ }
    }
    NavMenu { id: navMenu; visible: false }
    Sidebar { id: sidebar; width: 240; height: 700; collapsed: false; router: navigationRouterFixture }

    function init() {
        SettingsModel.preferences = ({})
        Prefs.rev++
        Navigation.screen = "source"
        Navigation.routeKey = "radio"
        sidebar.collapsed = false
        sidebar.expandedSources = {radio: true}
        Sources.asked = []
        Sources.show({ navigation_id: "collection", panels: [{ id: "radio", name: "Source", icon: "letterS",
            children: [{ id: "collection", title: "Collection" }] }] })
        wait(30)
    }

    function test_entries_follow_the_layout() {
        verify(findChild(sidebar, "deviceNavigation"))
        Prefs.sidebar = "home,library,artists,albums,tracks,genres,composers,compositions,folders,openMedia,-deviceSync"
        Prefs.rev++
        tryVerify(() => findChild(sidebar, "deviceNavigation") === null)
        Prefs.sidebar = "deviceSync,home,library,artists,albums,tracks,genres,composers,compositions,folders,openMedia"
        Prefs.rev++
        tryVerify(() => findChild(sidebar, "deviceNavigation") !== null)
        compare(sidebar.localPages[0].screen, "deviceSync")
        compare(sidebar.localPages.length, 11)
        Prefs.sidebar = ""
        Prefs.rev++
    }

    // A plugin with a display is a view of the library, not a source.
    function test_a_display_plugin_goes_with_the_library_pages() {
        const texts = () => {
            const all = []
            const walk = item => {
                if (!item.visible) return
                if (item.text === "Streaming" || item.objectName === "sourceParent") all.push([item.text, item.mapToItem(sidebar, 0, 0).y])
                for (const child of item.children) walk(child)
            }
            walk(sidebar)
            return all.sort((a, b) => a[1] - b[1]).map(entry => entry[0])
        }
        const radio = { id: "radio", name: "Source", icon: "letterS" }, shelf = { id: "shelf", name: "Shelf", icon: "disc" }
        Sources.displays = {shelf: "file:///shelf.qml"}
        Sources.show({ panels: [radio, shelf] })
        Sources.revision++
        tryVerify(() => texts().length === 3)
        compare(texts(), ["Shelf", "Streaming", "Source"])
        const places = navMenu.places.map(place => place.text)
        verify(places.indexOf("Shelf") < places.indexOf("Playlists"), "the closed sidebar's menu agrees")
        compare(places[places.length - 1], "Source")
        Sources.show({ panels: [shelf] })
        Sources.revision++
        tryVerify(() => texts().length === 1)
        compare(texts(), ["Shelf"], "with no source there is no heading")
        Sources.displays = {}
        Sources.revision++
        tryVerify(() => texts().length === 2)
        compare(texts(), ["Streaming", "Shelf"])
    }

    function test_global_playlist_grouping_can_collapse_and_return_to_one_list() {
        const list = {id: -2, name: "Cloud", track_count: 8, source: "radio", provider: "Source", mixed: false, artwork_path: "", folder_id: null, visible_sidebar: true, covers: [], source_icon: "", separate: false}
        Playlists.catalog = {folders: [], playlists: [list]}
        Playlists.rev++
        wait(20)
        const section = findChild(sidebar, "sidebarPlaylists")
        compare(section.rows.length, 1)
        verify(section.rows[0].showSourceBadge)
        Playlists.catalog = {group_sources:true,folders: [], playlists: [list]}
        Playlists.rev++
        wait(20)
        compare(section.rows[0].rowKind, 2)
        compare(section.rows.length, 2)
        section.toggleGroup(section.rows[0].expandKey)
        compare(section.rows.length, 1)
        Playlists.catalog = {group_sources:false,folders:[],playlists:[list]}
        Playlists.rev++
        wait(20)
        compare(section.rows.length,1)
        compare(section.rows[0].rowKind,0)
        verify(section.rows[0].showSourceBadge)
        Playlists.catalog = {folders: [], playlists: []}
        Playlists.rev++
    }
    function test_playlists_off_leave_one_entry_open_and_collapsed() {
        const shown = () => {
            const all = []
            const walk = item => {
                if (item.objectName === "navigationParent" && item.visible && item.text === "Playlists") all.push(item)
                for (const child of item.children) walk(child)
            }
            walk(sidebar)
            return all
        }
        verify(findChild(sidebar, "sidebarPlaylists"))
        compare(shown().length, 0, "open, the section stands for them")
        const place = findChild(sidebar, "sidebarPlaylistsPlace"), bottom = place.y + place.height
        // Both, for whoever wants them.
        Prefs.sidebar = "home,tracks,playlistManager,genres"
        tryVerify(() => shown().length === 1)
        verify(findChild(sidebar, "sidebarPlaylists"))
        sidebar.collapsed = true
        compare(shown().length, 1)
        sidebar.collapsed = false
        Prefs.playlistsInSidebar = false
        tryVerify(() => findChild(sidebar, "sidebarPlaylists") === null)
        compare(shown().length, 1)
        compare(place.y + place.height, bottom, "what is under it stays at the bottom")
        waitForRendering(sidebar)
        Navigation.page = ""
        mouseClick(shown()[0])
        compare(Navigation.page, "playlistManager")
        sidebar.collapsed = true
        compare(shown().length, 1, "collapsed, it is not there twice")
        sidebar.collapsed = false
        Prefs.playlistsInSidebar = true
        Prefs.sidebar = ""
        tryVerify(() => findChild(sidebar, "sidebarPlaylists") !== null)
        compare(shown().length, 0)
    }
    function test_child_uses_the_plugins_opaque_identity() {
        const child = findChild(sidebar, "sourceChild")
        verify(child.visible)
        verify(child.active)
        mouseClick(child)
        compare(Sources.asked.length, 0, "source work waits for the navigation acknowledgement")
        navigationRouterFixture.preparingRoute()
        compare(Sources.asked[Sources.asked.length - 1], ["child", "radio", "collection"])
        compare(Navigation.went, ["source", "radio"])
    }

    function test_children_collapse_only_through_the_source_caret() {
        const child = findChild(sidebar, "sourceChild")
        sidebar.collapsed = true
        verify(!child.visible)
        sidebar.collapsed = false
        Navigation.routeKey = "another"
        verify(child.visible)
        mouseClick(findChild(findChild(sidebar, "sourceParent"), "sourceCaret"))
        verify(!child.visible)
        compare(Sources.asked.length, 0)
    }
}
