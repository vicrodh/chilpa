import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Screens"

// A playlist goes to a collection whole from the sidebar's menu, the
// manager's and its page's, and its tracks from the bar of the ones chosen.
// With collections off, each is as it was.
TestCase {
    id: test
    name: "PlaylistCollect"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    TrackListModel { id: tracks }
    SidebarPlaylistActions { id: sidebarActions; sidebar: test }
    QtObject {
        id: manager
        function folderIds() { return [] }
        function folderNames() { return [] }
    }
    PlaylistManagerActions { id: managerActions; manager: manager }
    PlaylistSelectionBar { id: bar; y: 700; model: tracks; playlistName: "Mine" }
    PlaylistScreen { id: page; width: 1100; height: 600; playlistId: 21 }
    readonly property var mine: ({rowKind: 0, entryId: 21, playlistId: 21, name: "Mine", local: true, server: false, writable: true})
    readonly property var streamed: ({rowKind: 0, entryId: -14, playlistId: -14, name: "Mix", local: false, server: false, writable: false})
    readonly property var folder: ({rowKind: 1, entryId: 5, folderId: 5, name: "Folder", local: true})

    function init() { Mixtapes.reset(); Prefs.collectionsOn = false }
    function cleanup() { Prefs.collectionsOn = false; managerActions.close(); findChild(sidebarActions, "playlistsMenu").close() }

    // The menu's entries with collections off and on: the same but for one,
    // after `after`.
    function entered(menu, key, show, after) {
        show()
        const off = menu.entries.map(entry => entry[key] || "")
        menu.close()
        Prefs.collectionsOn = true
        show()
        const on = menu.entries.map(entry => entry[key] || ""), at = on.indexOf("collect")
        verify(!off.includes("collect"))
        compare(on.filter(act => act !== "collect"), off, "nothing else moved")
        if (after === null) return compare(at, -1)
        compare(on[at - 1], after)
        compare([menu.entries[at].text, menu.entries[at].glyph], ["Add to collection…", Icons.stack2])
        return at
    }

    function test_from_the_sidebar() {
        const menu = findChild(sidebarActions, "playlistsMenu")
        menu.chosen(entered(menu, "action", () => sidebarActions.row(mine, 0, 0), "queue"))
        Prefs.collectionsOn = false
        menu.chosen(entered(menu, "action", () => sidebarActions.row(streamed, 0, 0), "queue"))
        compare(Mixtapes.noted, ["ask:playlist:[21]", "ask:playlist:[-14]"])
        Prefs.collectionsOn = false
        entered(menu, "action", () => sidebarActions.row(folder, 0, 0), null)
    }

    function test_from_the_manager() {
        managerActions.chosen(entered(managerActions, "act", () => managerActions.show(mine, test, 0, 0), "play"))
        Prefs.collectionsOn = false
        managerActions.chosen(entered(managerActions, "act", () => managerActions.show(streamed, test, 0, 0), "play"))
        compare(Mixtapes.noted, ["ask:playlist:[21]", "ask:playlist:[-14]"])
        Prefs.collectionsOn = false
        entered(managerActions, "act", () => managerActions.show(folder, test, 0, 0), null)
    }

    function test_from_its_page() {
        const menu = page.data.find(child => child.extras !== undefined)
        const at = entered(menu, "act", () => menu.show(0, 0), "")
        compare(at, JSON.parse(menu.model.menuJson(-1)).length, "right after those that queue")
        menu.actionChosen(menu.entries[at])
        compare(Mixtapes.noted, ["ask:playlist:[21]"])
        compare(Navigation.page === "deviceSync", false, "the entry beside it is another")
        menu.close()
    }

    function test_the_tracks_chosen_in_a_playlist() {
        const button = findChild(bar, "playlistSelectionCollect"), narrow = bar.implicitWidth
        verify(!button.visible)
        Prefs.collectionsOn = true
        tryVerify(() => button.visible && bar.implicitWidth > narrow)
        compare(button.tip, "Add to collection…")
        button.clicked()
        compare(Mixtapes.noted, ["ask:tracks:[42,43]"])
    }
}
