import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import app.chilpa.playlists
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

TestCase {
    name: "PlaylistManagerActions"
    when: windowShown
    visible: true
    width: 960
    height: 600
    PlaylistManagerScreen { id: screen; anchors.fill: parent }

    // The mock's own rows, kept before any test adds to them.
    property var stored: []
    function initTestCase() { stored = PlaylistManager.rows.slice() }
    function mixed() {
        PlaylistManager.rows = stored.concat([{ kind: "Playlist", id: -9, name: "From a source", detail: "", source: "fixture", source_name: "fixture", artwork_path: "", covers: [], color: "", track_count: 5, play_count: 0, folder_id: null, local: false, writable: false, visible_sidebar: true }])
        Sources.state = Object.assign({}, Sources.state, {panels: [{id: "fixture", name: "Fixture", icon: "broadcast"}]})
        screen.reload()
    }
    function cleanup() {
        screen.source = ""
        PlaylistManager.rows = stored
        screen.reload()
    }
    function named(item, name) {
        const out = []
        const walk = node => { if (node.objectName === name) out.push(node); for (const child of node.children || []) walk(child) }
        walk(item)
        return out
    }

    // Whose playlists the page lists is chosen as on the Artists screen, and
    // kept: one source's, the library's own, or every one.
    function test_a_source_filter_lists_one_source_s_playlists() {
        mixed()
        compare(screen.rows.length, 2)
        const button = findChild(screen, "playlistSourceFilter")
        verify(button.visible, "two sources to tell apart")
        compare(button.text, "All sources")
        const menu = findChild(screen, "playlistSourceMenu")
        compare(menu.sources, ["local", "fixture"])
        menu.flip("local", false)
        compare(PlaylistManager.askedSource, "fixture")
        compare(screen.rows.map(row => row.name), ["From a source"])
        compare(button.text, "Fixture")
        compare(SettingsModel.kept("ui.playlists.source"), "fixture")
        menu.flip("fixture", false)
        compare(screen.source, "fixture", "the last one on stays on")
        menu.flip("local", true)
        compare(screen.rows.length, 2, "every source on is every list")
        compare(button.text, "All sources")
    }

    // Turned off in Settings while this page stays open, a source leaves the
    // rows and the menu, and comes back when it is on again.
    function test_a_source_turned_off_leaves_the_open_page() {
        mixed()
        const menu = findChild(screen, "playlistSourceMenu"), both = PlaylistManager.rows
        PlaylistManager.rows = stored
        Library.contentRev++
        compare(screen.rows.map(row => row.entryId), [7])
        compare(menu.sources, ["local"])
        PlaylistManager.rows = both
        Library.remoteRev++
        compare(screen.rows.length, 2)
        compare(menu.sources, ["local", "fixture"])
    }

    function cards() { return named(screen, "playlistCardName").map(name => name.parent.parent) }
    function cardOf(id) { return cards().find(card => card.modelData.entryId === id) }
    // Opens the shared menu from a card or a row and picks what it offers.
    function choose(menu, act, what) {
        tryCompare(menu, "opened", true, 2000, what || act)
        let item = null
        tryVerify(() => { item = menu.entryItems.find(row => row.entry !== undefined && row.entry.act === act); return !!item }, 2000,
            "the menu offers " + act + ": " + JSON.stringify(menu.entries.map(entry => entry.act)))
        waitForRendering(item)
        mouseClick(item, item.width / 2, item.height / 2)
    }

    // The grid draws the cards of the rest of the app: the cover wears
    // whose it is as a record's sources, Chilpa's mark for the library's own.
    function test_a_card_is_the_app_s_card_and_says_whose_it_is() {
        mixed()
        screen.grid = true
        tryVerify(() => cards().length === 2)
        const local = cardOf(7), source = cardOf(-9)
        verify(local.width === CardLayout.cardWidth, "a record's card size")
        verify(local.origin.chilpa === true)
        compare(source.origin.icon, "broadcast")
        compare(local.detail, "Chilpa · 3 tracks", "not the provider's key")
        compare(source.detail, "Fixture · 5 tracks")
        const mark = findChild(findChild(local, "playlistCardOrigin"), "sourceImage")
        tryCompare(mark, "status", Image.Ready, 2000, "Chilpa's mark is drawn, not the folder glyph")
        verify(String(mark.source).endsWith("chilpa-mono.svg"))
    }

    // Edit is reached from a card and from a row, through one menu.
    function test_edit_is_reachable_from_grid_and_list() {
        const menu = findChild(screen, "playlistActions")
        for (const grid of [true, false]) {
            screen.grid = grid
            wait(0)
            if (grid) {
                tryVerify(() => cards().length > 0)
                cards()[0].menuAsked(0, 0)
            } else {
                const button = findChild(screen, "playlistMore")
                waitForRendering(button)
                mouseClick(button, button.width / 2, button.height / 2)
            }
            choose(menu, "edit", grid ? "from a card" : "from a row")
            const dialog = findChild(screen, "playlistEditDialog")
            tryCompare(dialog, "opened", true)
            compare(findChild(dialog.contentItem, "playlistName").text, "Stored playlist")
            dialog.close()
            tryCompare(dialog, "visible", false)
        }
    }

    // Remove asks again. The library's own is deleted; a source's goes
    // through the facade, which deletes it at the source when it is the
    // listener's and stops following it otherwise.
    function test_remove_asks_again_before_it_removes() {
        mixed()
        screen.grid = true
        const menu = findChild(screen, "playlistActions")
        tryVerify(() => cards().length === 2)
        Playlists.removed = 0
        cardOf(7).menuAsked(0, 0)
        choose(menu, "remove")
        compare(Playlists.removed, 0, "nothing yet")
        const confirmation = findChild(screen,"playlistDeletionConfirmation")
        tryCompare(confirmation,"opened",true)
        compare(confirmation.title, "Delete “Stored playlist”?")
        findChild(confirmation.contentItem,"confirmationAccept").clicked()
        compare(Playlists.removed, 7)
        cardOf(-9).menuAsked(0, 0)
        verify(!menu.entries.some(entry => entry.act === "edit"), "someone else's list is not edited here")
        choose(menu, "remove")
        tryCompare(confirmation,"opened",true)
        compare(confirmation.message,"Remove this playlist from your library?", "only followed: taken from the library")
        findChild(confirmation.contentItem,"confirmationAccept").clicked()
        compare(Playlists.removed, -9)
    }

    // A source's list that is the listener's is edited at its source.
    function test_a_source_s_own_list_is_edited_at_its_source() {
        PlaylistManager.rows = stored.concat([{ kind: "Playlist", id: -10, name: "Mine there", detail: "", source: "fixture", source_name: "fixture", artwork_path: "", covers: [], color: "", track_count: 2, play_count: 0, folder_id: null, local: false, writable: true, visible_sidebar: true }])
        Sources.state = Object.assign({}, Sources.state, {cards: {"-10": {plugin: "fixture", ref: "playlist:10", title: "Mine there", editable: true}}})
        screen.reload()
        screen.grid = true
        tryVerify(() => cards().length === 2)
        const menu = findChild(screen, "playlistActions")
        cardOf(-10).menuAsked(0, 0)
        choose(menu, "edit")
        const editor = findChild(screen, "sourcePlaylistEditor")
        tryCompare(editor, "opened", true)
        compare(editor.info.ref, "playlist:10")
        compare(editor.mode, "update")
        editor.close()
    }

    // A server's own playlist is named and drawn as its server, never by
    // its key, and one the account may change is deleted there.
    function test_a_server_s_playlist_is_named_by_its_server_and_deleted_there() {
        PlaylistManager.servers = {"example:4f1c": {name: "Living room", icon: "server", enabled: true}}
        PlaylistManager.rows = stored.concat([{ kind: "Playlist", id: 12, name: "Road Trip", detail: "", source: "example:4f1c", source_name: "Living room", artwork_path: "", covers: [], color: "", track_count: 4, play_count: 0, folder_id: null, local: false, writable: true, visible_sidebar: true }])
        screen.reload()
        compare(screen.sourceLabel("example:4f1c"), "Living room", "not its raw key")
        compare(screen.iconOf("example:4f1c"), "server")
        const row = screen.rows.find(r => r.name === "Road Trip")
        verify(row.server && row.writable)
        const actions = findChild(screen, "playlistActions")
        actions.row = row
        verify(actions.removable, "the account may change it there")
        actions.row = Object.assign({}, row, {writable: false})
        verify(!actions.removable, "one it may only read stays")
        PlaylistManager.servers = ({})
    }

    // A change underneath never moves the page. The library's content moves
    // every few seconds while a server syncs: it reads nothing again. A
    // playlist's new cover raises Playlists.rev once: its card shows it, and
    // the grid and the list stay where they were left.
    function test_a_cover_that_comes_in_keeps_the_page_where_it_was_left() {
        const many = []
        for (let id = 1; id <= 200; ++id) many.push(Object.assign({}, stored[0], {id: id, name: "Playlist " + id}))
        for (const grid of [true, false]) {
            PlaylistManager.rows = many
            screen.grid = grid
            screen.reload()
            const view = screen.scrollView
            tryVerify(() => view.contentHeight > view.height + 1200, 5000, "the page has room to scroll")
            view.contentY = view.originY + 1200
            const read = screen.rows
            Library.contentRev++
            verify(screen.rows === read, "the library's content reads nothing again")
            Playlists.rev++
            verify(screen.rows === read, "the same rows are not set again")
            PlaylistManager.rows = many.map(row => row.id === 3 ? Object.assign({}, row, {artwork_path: "/cache/playlist-3.jpg"}) : row)
            Playlists.rev++
            compare(screen.rows[2].artwork, "/cache/playlist-3.jpg", "the new cover is on its card")
            compare(view.contentY - view.originY, 1200, grid ? "the grid stays" : "the list stays")
            wait(50)
            compare(view.contentY - view.originY, 1200, "and stays there")
        }
        screen.grid = true
    }
}
