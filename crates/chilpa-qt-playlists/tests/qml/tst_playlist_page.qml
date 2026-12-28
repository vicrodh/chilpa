import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.playlists
import app.chilpa.cover.maker
import app.chilpa.artwork
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"
import "../../qml/Patterns"

// A playlist of the library reads as a source's playlist does: a header
// with its cover and the source it lives in, the bar between rules with its
// order, a search and how much it holds, and its tracks.
TestCase {
    name: "PlaylistPage"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    PlaylistScreen { id: screen; width: 1100; height: 800; playlistId: 7 }
    // One this page does not edit itself: the stub edits positive ids only.
    PlaylistScreen { id: serverPage; y: 900; width: 1100; height: 800; playlistId: -3 }
    PlaylistHeader { id: lone; y: 500; width: 900; covers: ["file:///covers/one.jpg"] }
    PlaylistHeader { id: few; y: 500; width: 900; covers: ["file:///covers/one.jpg", "file:///covers/two.jpg", "file:///covers/three.jpg"] }
    PlaylistHeader { id: several; y: 500; width: 900; covers: ["one", "two", "three", "four"].map(name => "file:///covers/" + name + ".jpg") }

    // The covers come as addresses: four are a mosaic, and with fewer
    // the first is drawn whole, as the sidebar does: no tile is left empty.
    function test_the_cover_is_drawn_from_its_addresses() {
        const tiles = item => { const found = []; const walk = node => { if (node.hasOwnProperty("source") && node.hasOwnProperty("tint") && node.visible) found.push(node); for (const child of node.children || []) walk(child) }; walk(item); return found }
        const one = tiles(findChild(lone, "playlistHeaderCover"))
        compare(one.length, 1)
        compare(String(one[0].source), "file:///covers/one.jpg")
        const whole = tiles(findChild(few, "playlistHeaderCover"))
        compare(whole.length, 1)
        compare(String(whole[0].source), "file:///covers/one.jpg")
        const four = tiles(findChild(several, "playlistHeaderCover"))
        compare(four.length, 4)
        compare(four.map(tile => String(tile.source)), several.covers)
    }

    // A right click on the cover, or its button, offers to make one first.
    function test_its_cover_is_made_or_chosen_from_the_header() {
        const cover = findChild(screen, "playlistHeaderCover")
        verify(!findChild(findChild(lone, "playlistHeaderCover"), "playlistCoverButton").visible, "a header that does not offer it shows nothing new")
        const place = findChild(screen, "playlistCoverMenu")
        mouseClick(cover, 40, 60, Qt.RightButton)
        tryVerify(() => place.item !== null && place.item.opened)
        compare(place.item.entries[0].text, "Create cover…")
        place.item.chosen(0)
        compare(CoverMaker.calls[CoverMaker.calls.length - 1], ["request", "playlist", screen.playlistId])
        place.item.close()
        tryCompare(place.item, "visible", false)
        CoverMaker.made = [screen.playlistId]
        mouseMove(cover, 50, 70)
        const button = findChild(cover, "playlistCoverButton")
        tryCompare(button, "visible", true)
        mouseClick(button)
        tryCompare(place.item, "opened", true)
        compare(place.item.entries[0].text, "Edit cover…")
        place.item.close(); CoverMaker.made = []
        tryCompare(place.item, "visible", false)
    }

    function test_the_keyboard_reaches_the_cover_and_opens_its_menu() {
        const cover = findChild(screen, "playlistHeaderCover"), button = findChild(cover, "playlistCoverButton")
        const place = findChild(screen, "playlistCoverMenu")
        verify(!findChild(lone, "playlistHeaderCover").activeFocusOnTab, "nothing to do there, no stop")
        mouseMove(screen, screen.width - 1, screen.height - 1)
        verify(cover.activeFocusOnTab)
        tryCompare(button, "visible", false)
        cover.forceActiveFocus(Qt.TabFocusReason)
        tryCompare(button, "visible", true)
        for (const key of [Qt.Key_Space, Qt.Key_Return, Qt.Key_Menu]) {
            keyClick(key)
            tryVerify(() => place.item !== null && place.item.opened)
            keyClick(Qt.Key_Escape)
            tryCompare(place.item, "visible", false)
            tryCompare(cover, "activeFocus", true, 1000, "the menu gives the keyboard back")
        }
        keyClick(Qt.Key_Tab)
        tryCompare(cover, "activeFocus", false)
        keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
        tryCompare(cover, "activeFocus", true, 1000, "Tab walks through it")
        cover.focus = false
        tryCompare(button, "visible", false)
    }

    // White over the cover's darkened field; on the dynamic background the
    // header reads in the theme's colors, as QBZ's playlist page.
    function test_on_the_dynamic_background_the_header_reads_in_the_theme_s_colors() {
        Playlists.coverRows = {[screen.playlistId]: ["file:///covers/one.jpg"]}
        SettingsModel.albumHeader = "full"
        const header = findChild(screen, "playlistHeaderCover").parent
        verify(screen.contrasted, "white over the cover's field")
        ThemeModel.ambient = true
        verify(!screen.contrasted)
        compare(header.ink, Theme.color.textSecondary)
        ThemeModel.ambient = false
        SettingsModel.albumHeader = "off"
        Playlists.coverRows = {}
    }

    function test_it_is_headed_and_searched_as_a_source_s_playlist() {
        const tracks = findChild(screen, "playlistTracks")
        for (let i = 0; i < 5; i++)
            tracks.append({ trackId: i + 1, rowKind: 0, number: i + 1, title: "Song " + i, artist: "Band", album: "Record", sourceName: "", duration: "3:00", plays: 0,
                quality: "FLAC", tier: 2, available: true, playing: false, selected: false, headerLabel: "", headerMeta: "", art: "" })
        verify(findChild(screen, "playlistHeaderCover") !== null, "a cover where a source's playlist has its own")
        verify(findChild(screen, "playlistHeaderCover").visible)
        verify(findChild(screen, "playlistPlay").visible)
        const find = findChild(screen, "playlistTrackSearch")
        verify(find.visible, "a search above the rows, as on a source's playlist")
        find.text = "song 3"
        tryCompare(tracks, "key", "song 3", 2000, "what is typed reaches the rows once the typing stops")
        findChild(screen, "playlistPlay").clicked()
        compare(tracks.lastAction, "playAll")
        screen.playlistId = 8
        compare(find.text, "", "another playlist starts with nothing typed")
    }

    function test_large_playlist_recycles_and_maps_clicks_below_its_scrolling_header() {
        const tracks = findChild(screen, "playlistTracks")
        const view = screen.scrollView
        tracks.clear()
        for (let i = 0; i < 1970; ++i)
            tracks.append({trackId: i + 1, rowKind: 0, number: i + 1, title: "Track", artist: "Band", album: "Record",
                sourceName: "", duration: "3:00", plays: 0, quality: "FLAC", tier: 2, available: true,
                playing: false, selected: false, headerLabel: "", headerMeta: "", art: ""})
        tryCompare(view, "count", 1970)
        view.positionViewAtBeginning()
        view.forceLayout()
        const first = view.itemAtIndex(0)
        verify(first)
        const search = findChild(screen, "playlistTrackSearch")
        verify(search.mapToItem(view, 0, search.height).y < first.mapToItem(view, 0, 0).y)
        mouseClick(view, view.width * 0.35, first.mapToItem(view, 0, first.height / 2).y)
        compare(tracks.lastRow, 0)
        view.positionViewAtIndex(1969, ListView.End)
        view.forceLayout()
        tryVerify(() => view.itemAtIndex(1969)?.number === 1970)
        verify(view.contentItem.children.filter(item => item.rowKind !== undefined).length < 100)
        verify(search.mapToItem(view, 0, search.height).y < 0)
        tracks.clear()
        view.positionViewAtBeginning()
    }

    // A music server's own playlist plays whole from its header, wears the
    // server's icon, and takes changes only while the account may make them
    // there and none is on its way.
    function test_a_server_s_playlist_plays_from_its_header_and_changes_through_its_server() {
        const play = findChild(serverPage, "playlistPlay")
        verify(!play.visible, "neither ours nor a server's: it does not play whole from here")
        PlaylistManager.serverPlaylists = {"-3": {server: "Living room", icon: "server", writable: true, pending: false, left_out: 2}}
        Playlists.rev++
        tryCompare(play, "visible", true)
        verify(serverPage.ofServer && serverPage.changeable, "the account may change it there")
        compare(serverPage.server.icon, "server")
        PlaylistManager.serverPlaylists = {"-3": {server: "Living room", icon: "server", writable: true, pending: true, left_out: 0}}
        Playlists.rev++
        tryCompare(serverPage, "changeable", false)
        PlaylistManager.serverPlaylists = {"-3": {server: "Living room", icon: "server", writable: false, pending: false, left_out: 0}}
        Playlists.rev++
        tryCompare(serverPage, "changeable", false)
        verify(play.visible, "only read here, it still plays")
        PlaylistManager.serverPlaylists = ({})
        Playlists.rev++
        tryCompare(play, "visible", false)
    }

    // An occasion list is the library's own: it plays whole and wears
    // Chilpa's name, but its tags choose its tracks, so none is moved or
    // taken out by hand.
    function test_an_occasion_list_plays_but_is_not_changed_by_hand() {
        verify(screen.changeable, "an ordinary list of the library")
        PlaylistManager.tagLists = [7]
        Playlists.rev++
        tryCompare(screen, "changeable", false)
        verify(findChild(screen, "playlistPlay").visible, "it still plays whole")
        compare(findChild(screen, "playlistHint").text, "Its tags choose what it holds.")
        PlaylistManager.tagLists = []
        Playlists.rev++
        tryCompare(screen, "changeable", true)
    }

    // One made here for a server that makes a playlist only with tracks in
    // it says, in plain words, that it waits for them, and changes here.
    function test_a_playlist_not_sent_yet_says_it_waits_for_its_first_tracks() {
        PlaylistManager.serverPlaylists = {"-3": {server: "MacMini Plex", icon: "plex", writable: true, pending: false, held: "", left_out: 0, unsent: true}}
        Playlists.rev++
        tryCompare(serverPage, "ofServer", true)
        compare(findChild(serverPage, "playlistHero").meta, "Pending: it will be sent to MacMini Plex with its first tracks.")
        verify(serverPage.changeable, "renamed and deleted here")
        PlaylistManager.serverPlaylists = ({})
        Playlists.rev++
    }

    // While its server reads its library for the first time, a server's
    // playlist takes no change, and the page says why.
    function test_a_server_s_playlist_held_by_its_first_sync_says_so_and_takes_no_change() {
        const held = "Living room is still syncing its library for the first time. Try again when it finishes."
        PlaylistManager.serverPlaylists = {"-3": {server: "Living room", icon: "server", writable: true, pending: false, held: held, left_out: 0}}
        Playlists.rev++
        tryCompare(serverPage, "ofServer", true)
        compare(serverPage.changeable, false)
        compare(findChild(serverPage, "playlistHint").text, held)
        PlaylistManager.serverPlaylists = {"-3": {server: "Living room", icon: "server", writable: true, pending: false, held: "", left_out: 0}}
        Playlists.rev++
        tryCompare(serverPage, "changeable", true)
        PlaylistManager.serverPlaylists = ({})
        Playlists.rev++
    }

    // A server playlist's cover comes in with Playlists.rev, raised once by
    // the run of covers that changed it. A change of the library, as a sync
    // makes every few seconds, reads nothing of the open page again.
    function test_covers_are_read_again_when_a_playlist_changes_not_the_library() {
        const rows = {}
        Playlists.coverRows = rows
        Playlists.rev++
        compare(screen.covers.length, 0)
        // In place, as the real invokable: read again only when its revision moves.
        rows[screen.playlistId] = ["file:///covers/playlist.jpg"]
        Library.contentRev++
        compare(screen.covers.length, 0, "a change of the library reads the covers again")
        Playlists.rev++
        compare(screen.covers, ["file:///covers/playlist.jpg"])
        rows[screen.playlistId] = ["file:///covers/made.jpg"]
        Artwork.follow()
        compare(screen.covers, ["file:///covers/made.jpg"], "a cover chosen for one of its records is among them")
        Playlists.coverRows = {}
        Playlists.rev++
    }
}
