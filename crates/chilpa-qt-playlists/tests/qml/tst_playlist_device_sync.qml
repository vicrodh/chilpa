import QtQuick
import QtTest
import app.chilpa
import app.chilpa.devices
import "../../../chilpa-qt/qml/Components"
import "../../qml/Components"

// A playlist kept in Chilpa or on a server of mine goes to a device from its
// menus: the sidebar's, the manager's and its page's. A streaming service's
// has no files to copy, so the entry is there, greyed.
TestCase {
    id: test
    name: "PlaylistDeviceSync"
    when: windowShown
    visible: true
    width: 1000
    height: 700
    TrackListModel { id: tracks }
    QueueMenu {
        id: header
        model: tracks
        extras: [{separator: true}, {text: "Sync to device…", act: "sync", extra: true, enabled: true}]
    }
    SignalSpy { id: extra; target: header; signalName: "extraChosen" }
    SidebarPlaylistActions { id: sidebarActions; sidebar: test }
    QtObject {
        id: manager
        function folderIds() { return [] }
        function folderNames() { return [] }
    }
    PlaylistManagerActions { id: managerActions; manager: manager }
    readonly property var mine: ({rowKind: 0, entryId: 21, playlistId: 21, name: "Mine", local: true, server: false, writable: true})
    readonly property var theirs: ({rowKind: 0, entryId: 12, playlistId: 12, name: "Road Trip", local: false, server: true, writable: true})

    readonly property var streamed: ({rowKind: 0, entryId: 14, playlistId: 14, name: "Mix", local: false, server: false, writable: false})

    function init() {
        DeviceSync.lastAction = []
        Navigation.page = ""
        extra.clear()
    }
    function cleanup() { header.close(); managerActions.close(); findChild(sidebarActions, "playlistsMenu").close() }
    function entry(menu, key) { return menu.entries.find(line => line[key] === "sync") }

    function test_the_sidebar_offers_it_for_what_has_files_to_copy() {
        const menu = findChild(sidebarActions, "playlistsMenu")
        sidebarActions.row(test.streamed, 0, 0)
        compare(entry(menu, "action").enabled, false, "a streaming service's has no files")
        sidebarActions.row(test.theirs, 0, 0)
        compare(entry(menu, "action").enabled, true, "a server of mine gives its files")
        sidebarActions.row(test.mine, 0, 0)
        const sync = entry(menu, "action")
        compare(sync.enabled, true)
        menu.chosen(menu.entries.indexOf(sync))
        compare(DeviceSync.lastAction, ["playlist", 21])
        compare(Navigation.page, "deviceSync")
    }

    function test_the_manager_offers_it_for_what_has_files_to_copy() {
        managerActions.show(test.streamed, test, 0, 0)
        compare(entry(managerActions, "act").enabled, false)
        managerActions.close()
        managerActions.show(test.theirs, test, 0, 0)
        compare(entry(managerActions, "act").enabled, true)
        managerActions.close()
        managerActions.show(test.mine, test, 0, 0)
        const sync = entry(managerActions, "act")
        compare(sync.enabled, true)
        managerActions.chosen(managerActions.entries.indexOf(sync))
        compare(DeviceSync.lastAction, ["playlist", 21])
        compare(Navigation.page, "deviceSync")
    }

    // The page's menu is the shared one: a screen's own entries go after the
    // shared ones and come back to the screen.
    function test_the_page_menu_hands_its_own_entries_back() {
        header.show(0, 0)
        const sync = entry(header, "act")
        verify(sync !== undefined)
        header.actionChosen(sync)
        compare(extra.count, 1)
        compare(extra.signalArguments[0][0].act, "sync")
        compare(DeviceSync.lastAction, [], "the shared menu does not act on it itself")
    }
}
