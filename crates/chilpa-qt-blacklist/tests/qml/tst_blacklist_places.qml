import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.controls
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/sources/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/controls/qml/Components"
import "qrc:/qt/qml/app/chilpa/discovery/qml/Components"
import "../../qml/Components"

// Where something is hidden from: an artist's More, last and after a line;
// the amber banner that shows it again; the album menu's entry; a genre's
// menu, which names its subgenres before hiding them; a genre tile's right
// click; and the search menu, which finds the album in the row's own mark.
TestCase {
    id: test
    name: "BlacklistPlaces"
    when: windowShown
    visible: true
    width: 1200
    height: 800

    Component { id: headerOf; ArtistHeader { width: 1000 } }
    Component { id: bannerOf; BlacklistBanner { width: 800 } }
    Component { id: genreMenuOf; GenreBlockMenu { width: 400; height: 300 } }
    Component { id: genreButtonOf; GenreBlockButton {} }
    Component { id: tileOf; DiscoveryEntry { width: 200; height: 120 } }
    AlbumMenu { id: albumMenu }
    SearchModel {
        id: found
        property var menuEntries: []
        property int refreshed: 0
        function menuJson(index) { return JSON.stringify(menuEntries) }
        function refresh() { refreshed++ }
    }
    SearchMenu { id: searchMenu; search: found }
    SignalSpy { id: left; target: searchMenu; signalName: "left" }

    readonly property var jazz: ({ blocked: false, name: "Jazz", identity: "jazz", subgenres: ["Bebop", "Swing", "Fusion"], more: 2 })

    function init() {
        Blacklist.asked = []
        Blacklist.artists = []
        Blacklist.genres = ({})
        Blacklist.albumEntries = []
        found.menuEntries = []
        found.refreshed = 0
        found.requestedAction = ""
        left.clear()
    }
    function cleanup() {
        albumMenu.close()
        searchMenu.close()
    }
    function moreOf(header) {
        mouseClick(findChild(header, "moreAction"))
        const menu = findChild(header, "artistMoreMenu").item
        tryVerify(() => menu.opened)
        return menu
    }

    function test_an_artist_with_only_a_name_has_more_with_blacklist_last() {
        const header = createTemporaryObject(headerOf, test, { pageKey: "local artist:Artist A", info: { title: "Artist A", radio_id: -1 } })
        verify(findChild(header, "moreAction").visible, "a name is enough for More")
        const menu = moreOf(header)
        compare(menu.entries.map(entry => entry.text), ["Blacklist artist"])
        compare(menu.entries[0].glyph, SourceGlyphs.blindEye)
        menu.chosen(0)
        compare(Blacklist.asked, ["artist:Artist A@local artist:Artist A"])
        menu.close()
    }

    function test_the_artists_links_come_first_then_a_line_then_show_artist() {
        Blacklist.artists = ["Artist A"]
        Blacklist.rev++
        const header = createTemporaryObject(headerOf, test, { pageKey: "fixture native:artist:7",
            info: { title: "Artist A", radio_id: -1, links: [{ title: "Site", url: "https://example.org" }] } })
        const menu = moreOf(header)
        compare(menu.entries.length, 3)
        compare(menu.entries[0].text, "Site")
        verify(menu.entries[1].separator)
        compare(menu.entries[2].text, "Show artist")
        menu.chosen(2)
        compare(Blacklist.asked, ["artist:Artist A@fixture native:artist:7"])
        menu.close()
    }

    function test_the_banner_shows_only_while_hidden_and_shows_it_again() {
        const banner = createTemporaryObject(bannerOf, test, { kind: "artist", key: "Artist A", origin: "local artist:Artist A" })
        verify(!banner.visible)
        Blacklist.artists = ["Artist A"]
        Blacklist.rev++
        verify(banner.visible)
        compare(findChild(banner, "blacklistBannerText").text, "This artist is hidden from discovery")
        mouseClick(findChild(banner, "blacklistBannerShow"))
        compare(Blacklist.asked, ["artist:Artist A@local artist:Artist A"])
        const genre = createTemporaryObject(bannerOf, test, { kind: "genre", key: "genre:jazz" })
        verify(!genre.visible)
        Blacklist.genres = ({ "genre:jazz": Object.assign({}, test.jazz, { blocked: true }) })
        Blacklist.rev++
        verify(genre.visible)
        compare(findChild(genre, "blacklistBannerText").text, "This genre is hidden from discovery")
        mouseClick(findChild(genre, "blacklistBannerShow"))
        compare(Blacklist.asked[1], "genre:genre:jazz")
    }

    function test_the_album_menu_ends_with_the_blacklist_entry() {
        albumMenu.show(7, "Record", "Artist", 0, 100, 100)
        tryCompare(albumMenu, "opened", true)
        compare(albumMenu.entries.filter(entry => (entry.act || "").startsWith("blacklist:")).length, 0, "nothing when the facade offers nothing")
        albumMenu.close()
        Blacklist.albumEntries = [{ separator: true }, { act: "blacklist:block", text: "Block this album" }]
        albumMenu.show(7, "Record", "Artist", 0, 100, 100)
        tryCompare(albumMenu, "opened", true)
        const last = albumMenu.entries[albumMenu.entries.length - 1]
        compare(last.text, "Block this album")
        compare(last.glyph, SourceGlyphs.blindEye)
        compare(last.family, SourceGlyphs.font)
        verify(albumMenu.entries[albumMenu.entries.length - 2].separator)
        albumMenu.actionChosen(last)
        compare(Blacklist.asked, ["blacklist:block@7"])
    }

    function test_a_genre_with_subgenres_asks_first_and_names_three() {
        Blacklist.genres = ({ "genre:jazz": test.jazz })
        const host = createTemporaryObject(genreMenuOf, test)
        host.popupAt("genre:jazz", 10, 10)
        const menu = findChild(host, "genreBlockMenu").item
        tryVerify(() => menu.opened)
        compare(menu.entries[0].text, "Block this genre")
        menu.chosen(0)
        const confirm = findChild(host, "genreBlockConfirmation")
        tryVerify(() => confirm.item !== null && confirm.item.opened)
        compare(confirm.item.title, "Block Jazz?")
        compare(confirm.item.message, "Its subgenres are hidden too: Bebop, Swing, Fusion and 2 more.")
        compare(Blacklist.asked, [], "nothing goes before it is confirmed")
        confirm.item.confirmed()
        compare(Blacklist.asked, ["genre:genre:jazz"])
        confirm.item.close()
    }

    function test_a_genre_without_subgenres_or_already_hidden_does_not_ask() {
        Blacklist.genres = ({ "genre:swing": { blocked: false, name: "Swing", identity: "swing", subgenres: [], more: 0 },
            "genre:jazz": Object.assign({}, test.jazz, { blocked: true }) })
        const host = createTemporaryObject(genreMenuOf, test)
        host.popupAt("genre:swing", 10, 10)
        findChild(host, "genreBlockMenu").item.chosen(0)
        tryCompare(Blacklist, "asked", ["genre:genre:swing"])
        host.popupAt("genre:jazz", 10, 10)
        compare(findChild(host, "genreBlockMenu").item.entries[0].text, "Show genre")
        findChild(host, "genreBlockMenu").item.chosen(0)
        tryCompare(Blacklist, "asked", ["genre:genre:swing", "genre:genre:jazz"])
        verify(!findChild(host, "genreBlockConfirmation").active, "showing never asks")
        findChild(host, "genreBlockMenu").item.close()
    }

    function test_a_genre_page_more_opens_the_genre_menu() {
        Blacklist.genres = ({ "genre:jazz": test.jazz })
        const unknown = createTemporaryObject(genreButtonOf, test, { genre: "not a genre" })
        verify(!unknown.visible, "what the blacklist does not know as a genre has no More")
        const button = createTemporaryObject(genreButtonOf, test, { genre: "genre:jazz" })
        verify(button.visible)
        mouseClick(findChild(button, "genreMoreAction"))
        const menu = findChild(button, "genreBlockMenu").item
        tryVerify(() => menu.opened)
        compare(menu.entries[0].text, "Block this genre")
        menu.close()
    }

    function test_a_genre_tile_answers_a_right_click() {
        const tile = createTemporaryObject(tileOf, test, { entry: { kind: "genre", name: "Jazz", key: "genre:jazz" } })
        const spy = createTemporaryObject(spyOf, test, { target: tile })
        mouseClick(tile, 20, 20, Qt.RightButton)
        compare(spy.count, 1)
    }
    Component { id: spyOf; SignalSpy { signalName: "menuRequested" } }

    function test_the_search_menu_hands_the_block_to_the_facade_and_reads_again() {
        found.menuEntries = [{ act: "mark", kind: "album", key: "7", on: true, text: "Add to favorites" }, { separator: true }, { act: "blacklist:block", text: "Block this album" }]
        searchMenu.show(0, 10, 10)
        tryCompare(searchMenu, "opened", true)
        const at = searchMenu.entries.findIndex(entry => entry.act === "blacklist:block")
        compare(searchMenu.entries[at].glyph, SourceGlyphs.blindEye)
        compare(searchMenu.entries[at].family, SourceGlyphs.font)
        const rev = Blacklist.rev
        searchMenu.chosen(at)
        compare(found.requestedAction, "blacklist:block", "the facade does the blocking")
        compare(Blacklist.rev, rev + 1)
        compare(Blacklist.asked, ["reload"])
        compare(left.count, 0, "hiding a record does not leave the results")
    }
}
