import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/smart/lists/qml/Patterns"
import "../../qml/Patterns"
import "../../qml/Screens"

// The page of collections and the questions its menus ask: none, some and
// many of them, the ones a search leaves, their order, and what stays open
// when something could not be saved.
TestCase {
    id: test
    name: "MixtapesIndex"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    Component { id: pageOf; MixtapesScreen { width: 1100; height: 800 } }
    Component { id: hostOf; MixtapesHost {} }
    Component { id: windowHostOf; SmartListsHost {} }
    Component { id: oneOf; Item { property int routeId: 3; MixtapeScreen { objectName: "one"; width: 1100; height: 800 } } }

    readonly property var road: Mixtapes.mixtape(1, "Road", { count: 7, description: "Long ones for the car" })
    readonly property var b10: Mixtapes.mixtape(2, "B10", { count: 2 })
    readonly property var b2: Mixtapes.mixtape(3, "B2", { count: 9 })

    function init() {
        Mixtapes.reset()
        SettingsModel.preferences = ({})
        Navigation.went = []
        Navigation.page = ""
        Navigation.selectedId = 0
        Prefs.collectionsOn = true
        Prefs.collectionsInSidebar = true
    }
    function cleanup() { Prefs.collectionsOn = false; Prefs.collectionsInSidebar = false; I18n.choose("en") }

    function every(item, ok, found) {
        found = found || []
        if (ok(item)) found.push(item)
        for (const child of item.children || []) every(child, ok, found)
        return found
    }
    function names(page) { return every(page.scrollView.contentItem, item => item.entry !== undefined).sort((a, b) => a.y - b.y || a.x - b.x).map(item => item.entry.name) }
    function pageWith(lists) {
        Mixtapes.keep(lists)
        const page = createTemporaryObject(pageOf, test)
        waitForRendering(page)
        return page
    }
    function head(page) { return findChild(page, "mixtapesHead") }

    function test_none_offers_one_button() {
        const page = pageWith([])
        const buttons = every(page, item => item.visible && item instanceof PillButton)
        compare(buttons.map(button => button.objectName), ["mixtapesFirst"])
        compare(findChild(page, "mixtapesNone").text, "No collections yet")
        verify(!head(page).visible)
        const asked = createTemporaryObject(spyOf, test, { signalName: "editAsked" })
        buttons[0].clicked()
        compare(asked.signalArguments[0][0], 0, "a new one")
    }
    Component { id: spyOf; SignalSpy { target: Mixtapes } }

    function test_what_cannot_be_read_is_not_an_empty_page() {
        Mixtapes.unread = "The collections could not be read: it is locked"
        const page = pageWith([road])
        compare(findChild(page, "mixtapesError").text, "The collections could not be read: it is locked")
        verify(findChild(page, "mixtapesUnread").visible)
        compare(findChild(page, "mixtapesNone"), null)
        Mixtapes.unread = ""
        findChild(page, "mixtapesRetry").clicked()
        tryCompare(page, "error", "")
        tryVerify(() => names(page).length === 1)
    }

    function test_a_search_finds_by_description_and_without_accents() {
        const page = pageWith([road, b10, Mixtapes.mixtape(4, "Café de noche")])
        compare(names(page), ["Road", "B10", "Café de noche"])
        head(page).text = "THE CAR"
        tryVerify(() => names(page).join() === "Road")
        head(page).text = "cafe"
        tryVerify(() => names(page).join() === "Café de noche")
        head(page).text = "nobody"
        tryVerify(() => findChild(page, "mixtapesNoMatch").visible)
        verify(head(page).visible, "the search stays to be changed")
        head(page).text = ""
        tryVerify(() => names(page).length === 3)
    }

    function test_the_orders_and_their_direction() {
        const page = pageWith([road, b10, b2])
        const sort = findChild(page, "collectionSort"), menu = findChild(sort, "sortMenu")
        compare(sort.options.map(one => one.text), ["Custom", "Name", "Number of items", "Recently updated"])
        compare(names(page), ["Road", "B10", "B2"], "the listener's own")
        verify(!sort.turnable)
        const pick = index => menu.chosen(index)
        pick(1)
        tryVerify(() => names(page).join() === "B2,B10,Road")
        compare(menu.entries[1].glyph, Icons.chevronUp)
        pick(1)
        tryVerify(() => names(page).join() === "Road,B10,B2")
        compare(menu.entries[1].glyph, Icons.chevronDown, "the direction is in sight")
        pick(2)
        tryVerify(() => names(page).join() === "B2,Road,B10")
        compare(menu.entries[2].glyph, Icons.chevronDown)
        pick(3)
        tryVerify(() => names(page).join() === "B2,B10,Road")
        compare(SettingsModel.kept("ui.collections.order"), "updated")
        pick(0)
        tryVerify(() => names(page).join() === "Road,B10,B2")
    }

    function test_a_card_opens_plays_and_has_its_menu() {
        const page = pageWith([road, Mixtapes.mixtape(5, "Nothing in it", { count: 0 })])
        const cards = every(page.scrollView.contentItem, item => item.entry !== undefined)
        compare(cards.map(card => card.canPlay), [true, false])
        compare(cards[0].detail, "7 items")
        cards[0].activated()
        compare([Navigation.page, Navigation.selectedId], ["collection", 1])
        cards[0].played()
        compare(Mixtapes.noted, ["play:1:[]"])
        cards[0].menuAsked(10, 10)
        const menu = findChild(page, "mixtapeMenu")
        tryCompare(menu, "opened", true)
        compare(menu.entries.filter(entry => !entry.separator).map(entry => entry.text),
            ["Open", "Play now", "Shuffle", "Add to queue", "Play next", "Play later", "Rename", "Hide from sidebar", "Move up", "Move down", "Export…", "Export plain data…", "Delete…"])
        const choose = act => menu.chosen(menu.entries.findIndex(entry => entry.act === act))
        Mixtapes.noted = []
        for (const act of ["shuffle", "queue", "next", "later"]) choose(act)
        compare(Mixtapes.noted, ["shuffle:1:[]", "queue:1:[]", "next:1:[]", "later:1:[]"])
        Mixtapes.noted = []
        choose("down")
        choose("visible")
        compare(Mixtapes.noted.map(said => JSON.parse(said)), [{ id: 1, do: "move", step: 1 }, { id: 1, do: "visible", visible: false }])
        menu.close()
        cards[1].menuAsked(10, 10)
        compare(menu.entries.filter(entry => entry.enabled === false).map(entry => entry.act), ["play", "shuffle", "queue", "next", "later", "down", "export", "exportPlain"])
        menu.close()
    }

    function test_every_card_has_the_same_corners() {
        const covers = ["/a.png", "/b.png", "/c.png", "/d.png"]
        const page = pageWith([0, 1, 4].map(count => Mixtapes.mixtape(count + 1, "With " + count, { covers: covers.slice(0, count) })))
        const cards = every(page.scrollView.contentItem, item => item.entry !== undefined)
        const drawn = card => every(card, item => item.visible && item.corners !== undefined && item.opacity > 0).map(tile => [tile.corners.x, tile.corners.y, tile.corners.z, tile.corners.w].filter(Boolean))
        for (const card of cards) for (const corners of drawn(card)) verify(corners.every(corner => corner === Metrics.radiusCard), card.name + ": " + corners)
        compare(drawn(cards[2]).filter(corners => corners.length === 1).length, 4, "each tile of four rounds its own")
    }

    function test_they_move_only_in_their_own_order() {
        const page = pageWith([road, b10])
        const menu = findChild(page, "mixtapeMenu"), moves = () => menu.entries.some(entry => entry.act === "up")
        const ask = () => { every(page.scrollView.contentItem, item => item.entry !== undefined)[0].menuAsked(1, 1); const can = moves(); menu.close(); return can }
        verify(ask())
        head(page).orderPicked("name")
        tryVerify(() => names(page).join() === "B10,Road")
        verify(!ask(), "by name there is nowhere to move to")
        head(page).orderPicked("custom")
        head(page).text = "road"
        tryVerify(() => names(page).join() === "Road")
        verify(!ask(), "nor among those a search leaves")
    }

    function test_the_list_shows_the_same_and_is_kept() {
        const page = pageWith([road, b10])
        findChild(page, "mixtapesView").activated(0)
        tryCompare(page.scrollView, "objectName", "mixtapesList")
        compare(names(page), ["Road", "B10"])
        compare([SettingsModel.kept("ui.collections.view"), page.scrollScope], ["list", "list"])
        const line = every(page.scrollView.contentItem, item => item.entry !== undefined)[0]
        mouseClick(line, line.width / 2, line.height / 2)
        compare([Navigation.page, Navigation.selectedId], ["collection", 1])
        line.forceActiveFocus()
        findChild(line, "mixtapeLinePlay").clicked()
        compare(Mixtapes.noted, ["play:1:[]"])
        mouseClick(line, 60, 20, Qt.RightButton)
        tryCompare(findChild(page, "mixtapeMenu"), "opened", true)
        findChild(page, "mixtapeMenu").close()
    }

    // As its grid has them.
    function test_the_list_has_the_keys_of_the_grid() {
        SettingsModel.preferences = { "ui.collections.view": "list" }
        const page = pageWith(Array.from({ length: 40 }, (_, at) => Mixtapes.mixtape(at + 1, "Number " + (at + 1)))), view = page.scrollView
        compare([view.objectName, view.Accessible.role, view.Accessible.name], ["mixtapesList", Accessible.List, "Collections"])
        let presses = 0
        while (!view.activeFocus && presses++ < 30) keyClick(Qt.Key_Tab)
        verify(view.activeFocus, "Tab reaches them")
        compare([view.currentIndex, view.currentItem.activeFocus], [0, true])
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Up)
        compare([view.currentIndex, view.currentItem.activeFocus], [1, true])
        keyClick(Qt.Key_Return)
        compare([Navigation.page, Navigation.selectedId], ["collection", 2])
        keyClick(Qt.Key_End)
        compare(view.currentIndex, 39)
        const seen = () => view.currentItem.y >= view.contentY && view.currentItem.y + view.currentItem.height <= view.contentY + view.height
        verify(view.contentY > 0 && seen(), "it is brought into view")
        keyClick(Qt.Key_Space)
        compare(Navigation.selectedId, 40)
        keyClick(Qt.Key_Home)
        verify(view.currentIndex === 0 && seen())
        compare([view.currentItem.Accessible.role, view.currentItem.Accessible.name], [Accessible.Button, "Number 1, 1 item"])
        keyClick(Qt.Key_Menu)
        tryCompare(findChild(page, "mixtapeMenu"), "opened", true)
        findChild(page, "mixtapeMenu").close()
        compare(Mixtapes.noted, [])
        // One pressed is where the keys go on from.
        const third = every(view.contentItem, item => item.entry?.id === 3)[0]
        mouseClick(third, 60, 20)
        keyClick(Qt.Key_Down)
        compare([view.currentIndex, view.currentItem.activeFocus], [3, true])
    }

    function test_a_change_leaves_the_page_where_it_was() {
        const many = Array.from({ length: 60 }, (_, at) => Mixtapes.mixtape(at + 1, "Number " + (at + 1)))
        const page = pageWith(many), view = page.scrollView
        view.contentY = 900
        const drawn = every(view.contentItem, item => item.entry !== undefined)
        verify(drawn.length < many.length, "only what is in sight is made: " + drawn.length)
        const card = drawn.find(item => item.entry.id === 20)
        Mixtapes.change(JSON.stringify({ do: "edit", id: 20, name: "Renamed", description: "" }))
        tryVerify(() => card.name === "Renamed", 1000, "the same card, with its new name")
        compare(view.contentY, 900)
        head(page).text = "Number 1"
        tryVerify(() => view.contentY <= view.originY, 1000, "a search starts at the top")
    }

    function test_opening_the_page_reads_and_asks_for_nothing_else() {
        const page = pageWith([road])
        const read = Mixtapes.tally.catalog
        verify(read > 0 && read < 3, "read as it opens: " + read)
        wait(50)
        head(page).text = "road"
        head(page).orderPicked("name")
        findChild(page, "mixtapesView").activated(0)
        tryCompare(page.scrollView, "objectName", "mixtapesList")
        page.visible = false
        page.visible = true
        wait(50)
        compare([Mixtapes.noted, Mixtapes.tally.catalog], [[], read], "neither a search, an order nor a view reads again")
        Mixtapes.rev++
        compare(Mixtapes.tally.catalog, read + 1, "one that changed does, once")
        findChild(page, "mixtapesNew").clicked()
        compare(Mixtapes.tally.catalog, read + 1)
    }

    function test_the_toolbar_makes_a_new_one() {
        const page = pageWith([road])
        const asked = createTemporaryObject(spyOf, test, { signalName: "editAsked" })
        const make = findChild(page, "mixtapesNew")
        verify(make.visible)
        mouseClick(make)
        compare(asked.count, 1)
        compare(asked.signalArguments[0][0], 0, "a new one")
    }

    // What each line of the menu does, from the page of them all.
    function test_each_line_of_the_menu_data() {
        return [{ tag: "open", went: ["collection", 1] }, { tag: "play", noted: "play:1:[]" }, { tag: "shuffle", noted: "shuffle:1:[]" },
            { tag: "queue", noted: "queue:1:[]" }, { tag: "next", noted: "next:1:[]" }, { tag: "later", noted: "later:1:[]" },
            { tag: "edit", signal: "editAsked", said: [1] }, { tag: "delete", signal: "deleteAsked", said: [1, "Road"] },
            { tag: "visible", wrote: { id: 1, do: "visible", visible: false } },
            { tag: "up", wrote: { id: 1, do: "move", step: -1 } }, { tag: "down", wrote: { id: 1, do: "move", step: 1 } }]
    }
    function test_each_line_of_the_menu(data) {
        const page = pageWith([b10, road, b2]), menu = findChild(page, "mixtapeMenu")
        const asked = data.signal ? createTemporaryObject(spyOf, test, { signalName: data.signal }) : null
        every(page.scrollView.contentItem, item => item.entry?.id === 1)[0].menuAsked(10, 10)
        tryCompare(menu, "opened", true)
        const at = menu.entries.findIndex(entry => entry.act === data.tag)
        verify(at >= 0 && menu.entries[at].enabled !== false)
        menu.choose(at, 0)
        tryCompare(menu, "opened", false)
        compare([Navigation.page, Navigation.selectedId], data.went || ["", 0])
        compare(Mixtapes.noted.map(said => said.startsWith("{") ? JSON.parse(said) : said), data.wrote ? [data.wrote] : data.noted ? [data.noted] : [])
        if (asked) compare(asked.count, 1)
        if (asked) compare(Array.from(asked.signalArguments[0]), data.said)
    }

    // The questions.

    function test_enter_makes_one_and_opens_it() {
        const host = createTemporaryObject(hostOf, test)
        verify(!findChild(host, "mixtapeEditorLoader").active, "nothing is built before it is asked for")
        Mixtapes.editAsked(0)
        const editor = findChild(host, "mixtapeEditorLoader").item
        tryCompare(editor, "opened", true)
        const name = findChild(editor.contentItem, "mixtapeName"), save = findChild(editor.contentItem, "mixtapeSave")
        tryVerify(() => name.editing)
        verify(!findChild(editor.contentItem, "mixtapeDescription").visible && !save.enabled)
        keyClick(Qt.Key_Return)
        verify(editor.opened && Mixtapes.noted.length === 0, "without a name there is none")
        for (const letter of "Road") keyClick(letter)
        keyClick(Qt.Key_Return)
        compare(JSON.parse(Mixtapes.noted[0]), { do: "create", name: "Road" })
        tryCompare(editor, "opened", false)
        compare([Navigation.page, Navigation.selectedId], ["collection", 9])
    }

    function test_what_could_not_be_saved_stays_open_and_says_why() {
        Mixtapes.keep([road])
        const host = createTemporaryObject(hostOf, test)
        Mixtapes.editAsked(1)
        const editor = findChild(host, "mixtapeEditorLoader").item
        tryCompare(editor, "opened", true)
        const name = findChild(editor.contentItem, "mixtapeName"), about = findChild(editor.contentItem, "mixtapeDescription"), error = findChild(editor.contentItem, "mixtapeEditorError")
        compare([name.text, about.text], ["Road", "Long ones for the car"])
        name.text = "Long road"
        about.focusInput()
        Mixtapes.failure = "The collection could not be saved: the disk is full"
        keyClick(Qt.Key_Return)
        verify(editor.opened && error.visible)
        compare(error.text, "The collection could not be saved: the disk is full")
        compare(name.text, "Long road", "what was typed is still there")
        Mixtapes.failure = ""
        keyClick(Qt.Key_Return)
        tryCompare(editor, "opened", false)
        compare(JSON.parse(Mixtapes.noted[1]), { do: "edit", id: 1, name: "Long road", description: "Long ones for the car" })
        compare(Navigation.page, "", "an edit leads nowhere")
    }

    function test_one_that_is_gone_is_not_edited() {
        const host = createTemporaryObject(hostOf, test)
        Mixtapes.editAsked(44)
        const editor = findChild(host, "mixtapeEditorLoader").item
        tryCompare(editor, "opened", true)
        compare(findChild(editor.contentItem, "mixtapeEditorError").text, "That collection is gone.")
        findChild(editor.contentItem, "mixtapeName").text = "Road"
        verify(!findChild(editor.contentItem, "mixtapeSave").enabled, "nor under another name")
        editor.close()
    }

    function test_a_list_that_could_not_be_read_is_not_one_that_is_gone() {
        Mixtapes.keep([road])
        Mixtapes.unread = "The collections could not be read: it is locked"
        const host = createTemporaryObject(hostOf, test)
        Mixtapes.editAsked(1)
        const editor = findChild(host, "mixtapeEditorLoader").item
        tryCompare(editor, "opened", true)
        compare(findChild(editor.contentItem, "mixtapeEditorError").text, "The collections could not be read: it is locked")
        verify(!findChild(editor.contentItem, "mixtapeSave").enabled, "what it had is not known, and would be lost")
        editor.close()
        Mixtapes.unread = ""
        Mixtapes.editAsked(1)
        compare([findChild(editor.contentItem, "mixtapeName").text, findChild(editor.contentItem, "mixtapeEditorError").text], ["Road", ""])
        editor.close()
    }

    function test_deleting_asks_stays_with_its_error_and_leaves_the_page() {
        Mixtapes.keep([road])
        const host = createTemporaryObject(hostOf, test)
        Mixtapes.deleteAsked(1, "Road")
        const question = findChild(host, "mixtapeDeletionLoader").item
        tryCompare(question, "opened", true)
        compare(findChild(question.contentItem, "mixtapeDeletionMessage").text, "“Road” will be deleted. Your music stays as it is.")
        Mixtapes.failure = "The collection could not be saved: it is locked"
        keyClick(Qt.Key_Return)
        verify(question.opened && findChild(question.contentItem, "mixtapeDeletionError").visible)
        compare(Navigation.went, [])
        Mixtapes.failure = ""
        keyClick(Qt.Key_Return)
        tryCompare(question, "opened", false)
        compare(Navigation.went, ["forgot", "collection", 1])
    }

    function test_escape_closes_each_question_data() {
        return [{ tag: "a new one", ask: () => Mixtapes.editAsked(0), loader: "mixtapeEditorLoader" },
            { tag: "an edit", ask: () => Mixtapes.editAsked(1), loader: "mixtapeEditorLoader" },
            { tag: "a deletion", ask: () => Mixtapes.deleteAsked(1, "Road"), loader: "mixtapeDeletionLoader" }]
    }
    function test_escape_closes_each_question(data) {
        Mixtapes.keep([road])
        const host = createTemporaryObject(hostOf, test)
        data.ask()
        const question = findChild(host, data.loader).item
        tryCompare(question, "opened", true)
        keyClick(Qt.Key_Escape)
        tryCompare(question, "opened", false)
        compare(Mixtapes.noted, [])
        compare(Mixtapes.lists.length, 1)
    }

    function test_an_item_opens_and_a_refusal_is_told() {
        const host = createTemporaryObject(hostOf, test)
        Mixtapes.itemOpened("album", -5, "")
        compare([Navigation.page, Navigation.selectedId], ["album", -5])
        Mixtapes.itemOpened("sourceEntry", 0, "some key")
        compare(Navigation.went, ["sourceEntry", "some key"])
        Mixtapes.refused("Home is turned off.")
        const notice = every(host, item => item.item?.objectName === "mixtapeNotice")[0].item
        tryCompare(notice, "opened", true)
        compare(findChild(notice.contentItem, "mixtapeNoticeText").text, "Home is turned off.")
        notice.close()
    }

    // One's own page.

    function test_a_page_is_read_once_a_visit_and_left() {
        const route = createTemporaryObject(oneOf, test), page = findChild(route, "one")
        compare(Mixtapes.noted, ["open:3"])
        verify(!findChild(page, "mixtapeHero").visible, "nothing is made up while it is read")
        Mixtapes.page = JSON.stringify(Object.assign({ items: [], error: "" }, b2, { counted: "9 items · 40 tracks", covers: [] }))
        const hero = findChild(page, "mixtapeHero")
        verify(hero.visible)
        compare([hero.name, hero.sourceName, hero.meta], ["B2", "Collection", "9 items · 40 tracks"])
        hero.play()
        hero.shuffle()
        const visit = page.visit
        page.destroy()
        tryVerify(() => Mixtapes.noted.length === 4)
        compare(Mixtapes.noted, ["open:3", "play:3:[]", "shuffle:3:[]", "leave:" + visit])
    }

    function heading(said) {
        const page = findChild(createTemporaryObject(oneOf, test), "one")
        Mixtapes.page = JSON.stringify(Object.assign({ items: [], error: "" }, b2, said))
        return page
    }

    // A card and the page it opens show one cover.
    function test_the_heading_shows_what_the_card_does_data() {
        const covers = ["/music/a b.jpg", "/b.png", "/c.png", "/d.png"]
        return [0, 1, 2, 3, 4].map(count => ({ tag: String(count), covers: covers.slice(0, count), drawn: count === 4 ? 4 : Math.min(count, 1) }))
    }
    function test_the_heading_shows_what_the_card_does(data) {
        const cover = findChild(findChild(heading({ covers: data.covers }), "mixtapeHero"), "playlistHeaderCover")
        const tiles = every(cover, item => item.visible && item.corners !== undefined)
        compare(tiles.map(tile => tile.path), data.covers.slice(0, data.drawn))
        for (const tile of tiles) {
            const corners = [tile.corners.x, tile.corners.y, tile.corners.z, tile.corners.w]
            compare(corners.filter(corner => corner === Metrics.radiusCard).length, data.drawn === 4 ? 1 : 4, "its corners are a card's: " + corners)
            if (data.drawn === 1) compare([tile.width, tile.height], [cover.width, cover.height])
        }
        compare(every(cover, item => item.visible && item.glyph === Icons.stack2).length, data.covers.length ? 0 : 1, "with none, the glyph of its card")
    }

    function test_the_heading_shows_a_chosen_cover_whole() {
        const page = heading({ cover: "/music/a wide one.jpg", covers: ["/a.png", "/b.png", "/c.png", "/d.png"] })
        const cover = findChild(findChild(page, "mixtapeHero"), "playlistHeaderCover")
        const chosen = every(cover, item => item.corners !== undefined && decodeURIComponent(item.source) === "file:///music/a wide one.jpg")
        compare(chosen.length, 1)
        compare([chosen[0].contain, chosen[0].radius, chosen[0].width], [true, Metrics.radiusCard, cover.width])
    }

    function test_its_own_menu_does_not_open_it_again() {
        const page = heading({ covers: [] }), menu = findChild(page, "mixtapeMenu"), more = findChild(page, "playlistActions")
        compare(more.tip, "More actions", "it is no playlist")
        mouseClick(more)
        tryCompare(menu, "opened", true)
        const lines = menu.entries.filter(entry => !entry.separator).map(entry => entry.act)
        compare(lines, ["play", "shuffle", "queue", "next", "later", "edit", "visible", "describe", "makeCover", "cover", "uncover", "export", "exportPlain", "delete"])
        menu.choose(menu.entries.findIndex(entry => entry.act === "visible"), 0)
        compare(JSON.parse(Mixtapes.noted[Mixtapes.noted.length - 1]), { id: 3, do: "visible", visible: false })
    }

    function test_a_page_of_one_that_is_gone_says_so() {
        const route = createTemporaryObject(oneOf, test), page = findChild(route, "one")
        Mixtapes.page = JSON.stringify({ id: 0, items: [], error: "That collection is gone." })
        verify(!findChild(page, "mixtapeHero").visible && findChild(page, "mixtapeUnread").visible)
        compare(findChild(page, "mixtapeUnread").text, "That collection is gone.")
    }

    // The switch.

    function test_off_loads_nothing_of_it() {
        Prefs.collectionsOn = false
        const off = createTemporaryObject(windowHostOf, test), loader = findChild(off, "mixtapesHostLoader")
        verify(!loader.active && loader.item === null)
        Mixtapes.editAsked(0)
        Mixtapes.refused("nobody hears it")
        wait(20)
        compare(Mixtapes.noted, [])
        compare(findChild(off, "mixtapeEditorLoader"), null)
        Prefs.collectionsOn = true
        const on = createTemporaryObject(windowHostOf, test)
        tryVerify(() => findChild(on, "mixtapesHostLoader").item !== null)
    }
}
