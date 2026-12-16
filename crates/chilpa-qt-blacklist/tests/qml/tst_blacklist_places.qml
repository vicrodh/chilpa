import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"

// The blacklist's own pieces where something is hidden from: the amber
// banner that shows an artist or a genre again, and a genre's menu, which
// names its subgenres before hiding them. The places that host them (the
// artist's More, the album menu, the genre tile and the search menu) have
// their own tests with the change that wires them.
TestCase {
    id: test
    name: "BlacklistPlaces"
    when: windowShown
    visible: true
    width: 1200
    height: 800

    Component { id: bannerOf; BlacklistBanner { width: 800 } }
    Component { id: genreMenuOf; GenreBlockMenu { width: 400; height: 300 } }
    Component { id: genreButtonOf; GenreBlockButton {} }

    readonly property var jazz: ({ blocked: false, name: "Jazz", identity: "jazz", subgenres: ["Bebop", "Swing", "Fusion"], more: 2 })

    function init() {
        Blacklist.asked = []
        Blacklist.artists = []
        Blacklist.genres = ({})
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
}
