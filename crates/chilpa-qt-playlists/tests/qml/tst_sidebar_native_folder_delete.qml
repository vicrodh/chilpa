import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import "../../qml/Components"

// A plugin's own folder in the sidebar: offered for deletion only where the
// plugin marks it deletable, deleted by the plugin once asked again, and a
// refusal of the plugin said in the question instead of read as done.
TestCase {
    name: "SidebarNativeFolderDelete"
    when: windowShown
    visible: true
    width: 960
    height: 600
    SidebarPlaylists { id: sidebar; width: 240; height: 580 }
    SidebarPlaylistActions { id: actions; sidebar: sidebar }

    readonly property string refusal: "Move or delete the playlists in this folder first."

    function init() {
        Sources.asked = []
        Sources.show({native_actions: ({})})
        Playlists.catalog = {group_sources: false, folders: [], playlists: [
            {id: 21, name: "Mine", source: "", provider: "", mixed: true, visible_sidebar: true, track_count: 1,
                artwork_path: "", covers: [], custom_position: 0, updated_at: 1}],
            folder_sources: [{id: "source", name: "Catalog", icon: ""}],
            native_folders: [
                {source: "source", ref: "folder:a", name: "Rock", deletable: true},
                {source: "source", ref: "folder:b", name: "Jazz"},
                {source: "source", ref: "folder:c", name: "Blues", deletable: true, editable: false}]}
        sidebar.reload()
    }
    function cleanup() {
        if (menu().opened) menu().close()
        if (confirmation().visible) confirmation().close()
        tryCompare(confirmation(), "visible", false)
    }
    function menu() { return findChild(actions, "playlistsMenu") }
    function confirmation() { return findChild(actions, "playlistDeletionConfirmation") }
    function texts() { return menu().entries.map(entry => entry.text) }
    function folder(reference) { return sidebar.rows.find(row => row.nativeRef === reference) }
    function sent() { return Sources.asked.filter(call => call[0] === "native") }
    function confirmFolderDeletion(reference) {
        actions.row(folder(reference), 0, 0)
        menu().chosen(texts().indexOf("Delete folder…"))
        tryCompare(confirmation(), "opened", true)
        findChild(confirmation().contentItem, "confirmationAccept").clicked()
        tryCompare(confirmation(), "visible", false)
    }
    // Whether a text the listener reads is on screen inside an item.
    function shows(item, text) {
        if (item.visible && item.text === text) return true
        for (const child of item.children) if (shows(child, text)) return true
        return false
    }

    function test_deletable_native_folder_offers_delete() {
        actions.row(folder("folder:a"), 0, 0)
        compare(texts(), ["Edit folder", "Delete folder…"])
    }

    function test_unmarked_native_folder_offers_only_edit() {
        actions.row(folder("folder:b"), 0, 0)
        compare(texts(), ["Edit folder"])
        menu().close()
        tryCompare(menu(), "visible", false)
        actions.row(folder("folder:c"), 0, 0)
        verify(!menu().visible, "a folder its source cannot change offers nothing, deletable or not")
    }

    function test_confirming_sends_folder_delete() {
        actions.row(folder("folder:a"), 0, 0)
        menu().chosen(texts().indexOf("Delete folder…"))
        tryCompare(confirmation(), "opened", true)
        compare(confirmation().message, "Delete the folder “Rock” from Catalog?", "the question names the folder and its source")
        compare(sent().length, 0, "nothing goes to the plugin before the answer")
        findChild(confirmation().contentItem, "confirmationAccept").clicked()
        compare(sent().length, 1)
        compare(sent()[0][1], "source")
        const input = JSON.parse(sent()[0][2])
        compare(input.action, "folder.delete")
        compare(input.ref, "folder:a")
        verify(!!input.request_id, "the answer is matched to its request")
        compare(Object.keys(input).sort(), ["action", "ref", "request_id"])
    }

    function test_an_answer_without_error_refreshes_the_playlists() {
        const refreshes = Playlists.refreshes, polls = Sources.refreshCount
        confirmFolderDeletion("folder:a")
        const request = JSON.parse(sent()[0][2]).request_id
        Sources.show({native_actions: {source: {request_id: request, pending: true}}})
        tryVerify(() => Sources.refreshCount > polls, 2000, "the sources' state is read again while the plugin works")
        compare(Playlists.refreshes, refreshes, "nothing is refreshed before the plugin answers")
        Sources.show({native_actions: {source: {request_id: request, pending: false, result: {folders_changed: true}}}})
        tryCompare(Playlists, "refreshes", refreshes + 1)
        verify(!confirmation().visible, "a deletion that went through asks nothing more")
    }

    function test_a_refusal_is_shown() {
        const refreshes = Playlists.refreshes
        confirmFolderDeletion("folder:a")
        const request = JSON.parse(sent()[0][2]).request_id
        Sources.show({native_actions: {source: {request_id: "another", pending: false, error: "Not this one."}}})
        wait(50)
        verify(!confirmation().visible, "another request's answer is not this one's")
        Sources.show({native_actions: {source: {request_id: request, pending: false, error: refusal}}})
        tryCompare(confirmation(), "opened", true)
        verify(shows(confirmation().contentItem, refusal), "the plugin's words are on screen")
        compare(Playlists.refreshes, refreshes, "a refused deletion refreshes nothing")
        findChild(confirmation().contentItem, "confirmationAccept").clicked()
        compare(sent().length, 2, "the refused deletion may be asked again")
        compare(JSON.parse(sent()[1][2]).ref, "folder:a")
    }

    // The dialog is shared with the library's own playlists and folders: one
    // asked after a plugin's folder stays in the library.
    function test_a_local_deletion_after_a_plugin_folder_stays_local() {
        actions.row(folder("folder:a"), 0, 0)
        menu().chosen(texts().indexOf("Delete folder…"))
        tryCompare(confirmation(), "opened", true)
        findChild(confirmation().contentItem, "confirmationCancel").clicked()
        tryCompare(confirmation(), "visible", false)
        actions.row(sidebar.rows.find(row => row.playlistId === 21), 0, 0)
        menu().chosen(menu().entries.map(entry => entry.action).indexOf("deletePlaylist"))
        tryCompare(confirmation(), "opened", true)
        findChild(confirmation().contentItem, "confirmationAccept").clicked()
        compare(Playlists.removed, 21)
        compare(sent().length, 0, "the plugin is not asked")
    }
}
