import QtQuick
import QtQuick.Controls.Basic
import QtTest
import app.chilpa
import app.chilpa.artwork
import app.chilpa.kit
import app.chilpa.discovery
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../../qml/Screens"
import "../../qml/Patterns"
import "../../qml/Components"

// The page of one label: its logo, what the library holds of it and the
// menu that changes the logo.
TestCase {
    id: test
    name: "LabelPage"
    when: windowShown
    width: 1080
    height: 700
    visible: true

    readonly property string longName: "Under exclusive licence to a division of a very long company name, a subsidiary of another holding group, ".repeat(3)
    readonly property url picture: "qrc:/qt/qml/app/chilpa/kit/assets/logo.png"

    Component { id: screenMaker; DiscoveryScreen { anchors.fill: parent; mode: "labels" } }
    Component { id: headerMaker; LabelHeader { width: 900 } }
    Component { id: entryMaker; DiscoveryEntry { width: Metrics.discoveryEntryWidth } }
    Component { id: rowMaker; EntitySidebarRow { width: Metrics.scenePanelRailWidth } }

    function init() {
        Artwork.labels = ({})
        Artwork.removedLabels = ({})
        Artwork.asked = []
        Visit.kept = ({})
        Navigation.went = []
        Library.excludedSources = []
        Artwork.rev++
    }
    function open(name) { return createTemporaryObject(screenMaker, this, { routeKey: JSON.stringify({ kind: "label", name: name }) }) }
    function menuOf(page) {
        const logo = findChild(page, "labelPageLogo")
        mouseClick(logo, logo.width / 2, logo.height / 2, Qt.RightButton)
        tryVerify(() => findChild(page, "labelLogoMenu")?.opened === true)
        return findChild(page, "labelLogoMenu")
    }
    function acts(menu) { return menu.entries.map(row => row.act).join() }

    function test_the_page_opens_with_the_logo_the_name_and_what_the_library_holds() {
        const page = open("Blue Note")
        const header = findChild(page, "labelHeader")
        verify(header.visible)
        const logo = findChild(header, "labelPageLogo")
        compare(logo.width, Metrics.labelPageLogo)
        compare(logo.height, Math.round(Metrics.labelPageLogo * 2 / 3))
        compare(findChild(header, "labelName").text, "Blue Note")
        compare(findChild(page, "discoveryTools").title, "", "the name is said once")

        const facts = findChild(header, "labelFacts")
        tryVerify(() => facts.requests.length === 1)
        compare(facts.requests[0].kind, "label")
        compare(JSON.parse(facts.requests[0].key).name, "Blue Note")
        const before = [header.height, findChild(header, "labelName").y]
        facts.document = JSON.stringify({ items: [], total: 0, albums: 2, tracks: 18, length: "1 h 40 min" })
        compare(findChild(header, "labelCounts").text, "2 albums · 18 tracks · 1 h 40 min")
        compare([header.height, findChild(header, "labelName").y], before, "nothing moves when the counts arrive")
        facts.document = JSON.stringify({ items: [], total: 0, albums: 0, tracks: 0, length: "0 s" })
        compare(findChild(header, "labelCounts").text, "0 albums · 0 tracks")
    }

    function test_the_counts_follow_the_library_and_a_hidden_page_asks_for_nothing() {
        const page = open("Blue Note")
        const facts = findChild(page, "labelFacts")
        tryVerify(() => facts.requests.length === 1)
        Library.excludedSources = ["local:default"]
        tryVerify(() => facts.requests.length === 2)
        compare(JSON.parse(facts.requests[1].key).excluded_sources, ["local:default"])
        Library.contentRev++
        tryVerify(() => facts.requests.length === 3)
        page.visible = false
        Library.contentRev++
        wait(20)
        compare(facts.requests.length, 3)
        page.visible = true
        tryVerify(() => facts.requests.length === 4)
        const other = createTemporaryObject(screenMaker, this, {})
        wait(20)
        compare(findChild(other, "labelFacts").requests.length, 0, "the list of labels has no header")
        verify(!findChild(other, "labelHeader").visible)
    }

    function test_the_buttons_that_play_stand_beside_the_logo() {
        const page = open("Blue Note")
        const buttons = findChild(page, "collectionActions")
        verify(buttons.visible)
        const header = findChild(page, "labelHeader")
        const logo = findChild(header, "labelPageLogo")
        const at = buttons.mapToItem(header, 0, 0)
        verify(at.x > logo.width, "to the right of the logo")
        tryVerify(() => Math.abs(buttons.mapToItem(header, 0, buttons.height).y - logo.height) <= 1, 1000, "level with its foot")
        const height = header.height
        page.changeTab(1)
        verify(!buttons.visible, "the artists of a label are not played")
        compare(header.height, height)
        const genre = createTemporaryObject(screenMaker, this, { mode: "genres", routeKey: JSON.stringify({ kind: "genre", name: "Jazz" }) })
        genre.changeTab(1)
        tryVerify(() => findChild(genre, "collectionActions").visible)
        verify(!findChild(genre, "labelHeader").visible)
    }

    // All that a place says to whoever looks for its logo.
    function asks(place) {
        const resolver = resolverIn(place)
        const said = {}
        for (const key in resolver) if (key !== "objectName" && typeof resolver[key] !== "function") said[key] = resolver[key]
        return JSON.stringify(said)
    }
    function test_the_page_looks_a_missing_logo_up_exactly_as_a_label_card_does() {
        const page = asks(open("Blue Note"))
        const said = JSON.parse(page)
        compare([said.label, said.name, said.active].join(), "true,Blue Note,true")
        for (const [maker, properties] of [[entryMaker, { entry: { kind: "label", name: "Blue Note" } }], [rowMaker, { kind: "label", name: "Blue Note" }]])
            compare(page, asks(createTemporaryObject(maker, this, properties)))
    }

    function test_a_logo_arrives_in_the_place_of_the_glyph() {
        const header = createTemporaryObject(headerMaker, this, { name: "Blue Note" })
        const logo = findChild(header, "labelPageLogo")
        tryVerify(() => findChild(logo, "artFallback") !== null)
        const before = [logo.width, logo.height, header.height]
        findChild(logo, "portraitResolver").source = test.picture
        tryCompare(logo, "ready", true)
        compare([logo.width, logo.height, header.height], before)
    }

    function test_the_menu_offers_what_an_artist_s_picture_has() {
        const page = open("Blue Note")
        compare(acts(menuOf(page)), "find,choose")
        findChild(page, "labelLogoMenu").chosen(1)
        compare(Artwork.asked, ["choose label Blue Note"])
        findChild(page, "labelLogoMenu").close()

        const logo = findChild(page, "labelPageLogo")
        const resolver = findChild(logo, "portraitResolver")
        resolver.source = test.picture
        tryCompare(logo, "ready", true)
        const menu = menuOf(page)
        compare(acts(menu), "choose,forget,view,save", "one found by itself can be taken away too")
        menu.chosen(3)
        compare(Artwork.asked[1], "save Blue Note")
        menu.chosen(1)
        compare(Artwork.asked[2], "remove label Blue Note")
        compare(resolver.active, false, "and it does not come back by itself")
        compare(logo.source.toString(), "")
        menu.close()

        const again = menuOf(page)
        compare(acts(again), "find,choose")
        again.chosen(0)
        compare(Artwork.asked[3], "look for label Blue Note")
        compare([resolver.active, resolver.looks].join(), "true,1")
        compare(findChild(logo, "portraitSearch").text, "Looking for an image…")
    }

    function shownWhole() { return findChild(test.Overlay.overlay, "lightboxPicture") }
    function test_a_click_shows_the_logo_whole() {
        const page = open("Blue Note")
        const logo = findChild(page, "labelPageLogo")
        mouseClick(logo)
        verify(!shownWhole(), "there is nothing to show")
        findChild(logo, "portraitResolver").source = test.picture
        tryCompare(logo, "ready", true)
        mouseClick(logo)
        tryVerify(() => shownWhole()?.source.toString() === test.picture.toString())
        keyClick(Qt.Key_Escape)
        tryVerify(() => !shownWhole()?.visible)
    }

    function test_a_chosen_logo_shows_everywhere_at_once_and_is_never_looked_for() {
        const places = [open("Blue Note"), createTemporaryObject(entryMaker, this, { entry: { kind: "label", name: "Blue Note" } }),
            createTemporaryObject(rowMaker, this, { kind: "label", name: "Blue Note" })]
        const other = createTemporaryObject(rowMaker, this, { kind: "label", name: "ECM" })
        for (const place of [...places, other]) {
            resolverIn(place).source = "file:///found.jpg"
            verify(shows(place, "file:///found.jpg"))
        }
        Artwork.labels = ({ "Blue Note": test.picture })
        Artwork.rev++
        for (const place of places) {
            const resolver = resolverIn(place)
            compare(resolver.active, false)
            resolver.source = "file:///found-later.jpg"
            verify(shows(place, test.picture))
        }
        compare(resolverIn(other).active, true)
        verify(!shows(other, test.picture))
        Artwork.removeLabel("Blue Note")
        for (const place of places) {
            compare(resolverIn(place).active, false)
            verify(!shows(place, test.picture))
        }
    }
    function logoIn(place) {
        const logo = findChild(place, "labelPageLogo") || findChild(place, "labelLogo")
        verify(logo, "the place has a logo")
        return logo
    }
    // The page holds the portrait of a composer too: the logo's own resolver.
    function resolverIn(place) { return findChild(logoIn(place), "portraitResolver") }
    function shows(place, source) { return logoIn(place).source.toString() === source.toString() }

    function test_a_long_name_and_a_narrow_page_keep_the_logo_and_the_buttons() {
        const header = createTemporaryObject(headerMaker, this, { name: test.longName, width: 420 })
        const logo = findChild(header, "labelPageLogo")
        const name = findChild(header, "labelName")
        compare(logo.width, 140, "a third of the page")
        compare(name.lineCount, 3)
        verify(name.truncated)
        verify(name.mapToItem(header, name.width, 0).x <= header.width + 1)
        verify(header.height >= findChild(header, "labelCounts").mapToItem(header, 0, findChild(header, "labelCounts").height).y)
    }
}
