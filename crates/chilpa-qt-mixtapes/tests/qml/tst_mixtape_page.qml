import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/smart/lists/qml/Patterns" as SmartLists
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Screens"
import "../../qml/Theme/MixtapeItems.js" as MixtapeItems
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/NaturalOrder.js" as NaturalOrder

// One collection's page: its items in each view, what is done with one and
// with several, where a drag leaves one, and its random mix.
TestCase {
    id: test
    name: "MixtapePage"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    Component { id: routeOf; Item { property int routeId: 3; width: 1100; height: 800; MixtapeScreen { objectName: "one"; anchors.fill: parent } } }
    Component { id: hostOf; MixtapesHost {} }
    Component { id: spyOf; SignalSpy { target: Mixtapes } }
    Component { id: makerOf; QtObject { property bool here: true; property int rev: 0; property var mine: []; property var asked: []; function editable(id) { return mine.includes(id) } function request(id) { asked = asked.concat([id]) } } }

    readonly property var local: ({ id: "local:default", name: "Local library", icon: "" })
    readonly property var radio: ({ id: "plugin:radio", name: "The radio", icon: "" })
    function item(id, title, more) {
        return Object.assign({ id: id, kind: "album", label: "Album", title: title, artist: "Ana", cover: "", year: 1990 + id, tracks: 10 - id,
            quality: { label: "FLAC", tier: 2 }, source: local, available: true, why: "" }, more || {})
    }
    readonly property var road: [
        item(1, "B10"),
        item(2, "Song of rain", { kind: "track", label: "Track", tracks: null, year: null }),
        item(3, "B2", { artist: "Zoé" }),
        item(4, "Late", { kind: "playlist", label: "Playlist", artist: "", year: null, source: radio, available: false, why: "The radio is turned off" }),
        item(5, "New ones", { kind: "smart", label: "Smart playlist", artist: "", year: null, tracks: null, source: { id: "chilpa", name: "Chilpa", icon: "" } })
    ]

    function init() {
        Mixtapes.reset()
        SettingsModel.preferences = ({})
        Navigation.went = []
        Navigation.page = ""
        Navigation.selectedId = 0
        Prefs.collectionsOn = true
    }
    function cleanup() { Prefs.collectionsOn = false; I18n.choose("en") }

    function every(item, ok, found) {
        found = found || []
        if (ok(item)) found.push(item)
        for (const child of item.children || []) every(child, ok, found)
        return found
    }
    function tell(items, more) { Mixtapes.page = JSON.stringify(Object.assign({ error: "", items: items }, Mixtapes.mixtape(3, "Road", { count: items.length, counted: items.length + " items" }), more || {})) }
    function pageWith(items, more, look) {
        if (look) SettingsModel.keep("ui.collections.3", JSON.stringify(look))
        const route = createTemporaryObject(routeOf, test), page = findChild(route, "one")
        tell(items, more)
        waitForRendering(route)
        tryVerify(() => items.length === 0 || drawn(page).length > 0)
        Mixtapes.noted = []
        return page
    }
    // What is made of each item, in the order they are seen.
    function drawn(page) {
        const view = page.scrollView, found = []
        for (let index = 0; view && index < view.count; index++) if (view.itemAtIndex(index)) found.push(view.itemAtIndex(index))
        return found
    }
    function over(card) { return findChild(card, "mixtapeCardOver") }
    function titles(page) { return drawn(page).map(one => one.entry.title) }
    function row(page, title) { return drawn(page).find(one => one.entry.title === title) }
    function press(page, title, keys) { const one = row(page, title); mouseClick(one, 300, Metrics.rowPlaylist / 2, Qt.LeftButton, keys || Qt.NoModifier) }
    function tools(page) { return findChild(page, "mixtapeTools") }
    function find(page, text) { findChild(page, "mixtapeSearch").text = text; tryCompare(tools(page), "typed", text.trim()) }
    function order(page, value) { findChild(page, "mixtapeSort").picked(value) }
    function menuOf(page, title) {
        mouseClick(row(page, title), 300, 20, Qt.RightButton)
        const menu = findChild(page, "mixtapeItemMenu")
        tryCompare(menu, "opened", true)
        return menu
    }
    function lines(menu) { return menu.entries.filter(entry => !entry.separator).map(entry => entry.act) }
    function choose(menu, act) { menu.choose(menu.entries.findIndex(entry => entry.act === act), 0); tryCompare(menu, "opened", false) }
    function wrote() { return Mixtapes.noted.filter(said => said.startsWith("{")).map(said => JSON.parse(said)) }

    // The rows.

    function test_a_row_still_opens_after_sorting_and_searching() {
        const page = pageWith(road)
        compare(titles(page), ["B10", "Song of rain", "B2", "Late", "New ones"])
        press(page, "B2")
        compare(Mixtapes.noted, ["item:3"])
        order(page, "name")
        tryVerify(() => titles(page).join() === "B2,B10,Late,New ones,Song of rain")
        press(page, "B10")
        find(page, "zoe")
        tryVerify(() => titles(page).join() === "B2")
        press(page, "B2")
        compare(Mixtapes.noted, ["item:3", "item:1", "item:3"], "each the one that was pressed")
    }

    function test_the_orders_leave_what_nobody_knows_for_the_end() {
        const page = pageWith(road)
        order(page, "year")
        tryVerify(() => titles(page).join() === "B2,B10,Late,New ones,Song of rain")
        order(page, "year-asc")
        tryVerify(() => titles(page).join() === "B10,B2,Late,New ones,Song of rain")
        order(page, "tracks")
        tryVerify(() => titles(page).join() === "B10,B2,Late,New ones,Song of rain")
        order(page, "tracks-asc")
        tryVerify(() => titles(page).join() === "Late,B2,B10,New ones,Song of rain")
    }

    function test_a_row_plays_from_its_cover_and_says_what_it_is() {
        const page = pageWith(road), one = row(page, "B2")
        mouseMove(one, 300, 20)
        tryVerify(() => findChild(one, "mixtapeRowPlay") !== null)
        const art = findChild(one, "mixtapeRowArt")
        mouseClick(art, art.width / 2, art.height / 2)
        compare(Mixtapes.noted, ["play:3:[3]"])
        compare(findChild(one, "mixtapeRowKind").text, "Album")
        compare([findChild(one, "mixtapeRowTier").visible, findChild(one, "mixtapeRowTier").tier], [true, 2])
        compare(every(one, piece => piece.Accessible?.name?.startsWith("B2")).length > 0, true)
    }

    function test_a_dimmed_item_says_why_and_can_be_removed() {
        const page = pageWith(road), one = row(page, "Late")
        mouseMove(one, 300, 20)
        tryVerify(() => TipState.text === "The radio is turned off")
        compare(findChild(one, "mixtapeRowPlay"), null, "there is nothing to play")
        compare([findChild(one, "mixtapeRowTitle").parent.parent.opacity, findChild(row(page, "B2"), "mixtapeRowTitle").parent.parent.opacity], [Metrics.disabledOpacity, 1])
        const menu = menuOf(page, "Late")
        compare(menu.entries.filter(entry => entry.enabled === false).map(entry => entry.act), ["play", "queue", "next", "later"])
        choose(menu, "remove")
        compare(wrote(), [{ id: 3, do: "remove", items: [4] }])
    }

    function test_a_row_has_its_menu() {
        const page = pageWith(road), menu = menuOf(page, "B2")
        compare(menu.entries.filter(entry => !entry.separator).map(entry => entry.text),
            ["Play now", "Add to queue", "Play next", "Play later", "Open", "Go to artist", "Add to collection…", "Move up", "Move down", "Remove from collection"])
        for (const act of ["play", "queue", "next", "later", "open", "collect"]) menu.chosen(menu.entries.findIndex(entry => entry.act === act))
        compare(Mixtapes.noted, ["play:3:[3]", "queue:3:[3]", "next:3:[3]", "later:3:[3]", "item:3", "ask:items:[3]"])
        Mixtapes.noted = []
        menu.chosen(menu.entries.findIndex(entry => entry.act === "up"))
        menu.chosen(menu.entries.findIndex(entry => entry.act === "down"))
        compare(wrote(), [{ id: 3, do: "move_item", item: 3, to: 1 }, { id: 3, do: "move_item", item: 3, to: 3 }])
        menu.close()
        const other = menuOf(page, "New ones")
        verify(!lines(other).includes("artist"), "nobody made it")
        compare(other.entries.filter(entry => entry.enabled === false).map(entry => entry.act), ["down"], "it is the last one")
        other.close()
    }

    // Taking out.

    // It is a short way through the library's order, never another one.
    function test_the_names_go_in_the_natural_order() {
        const parts = ["", "a", "b", "\u00c9", " ", "0", "00", "1", "7", "10", "19", "2"], names = []
        for (const one of parts) for (const two of parts) for (const three of ["", "a", "0", "3", "12"]) names.push(one + two + three)
        let decided = 0
        const folded = names.map(NaturalOrder.folded)
        for (let a = 0; a < names.length; a += 3) for (let b = 0; b < names.length; b += 2) {
            const quick = Math.sign(MixtapeItems.compared(folded[a], folded[b])), whole = NaturalOrder.compare(names[a], names[b])
            if (quick !== 0) decided++
            if (quick !== 0 && quick !== whole) fail(JSON.stringify([names[a], names[b], quick, whole]))
        }
        verify(decided > 10000, decided)
        const all = names.map((name, at) => item(at + 1, name, { artist: "" })), sorted = names.slice().sort(NaturalOrder.compare)
        compare(MixtapeItems.shown(all, "", "name", [], []).map(one => one.title), sorted)
    }

    function many(count) { return Array.from({ length: count }, (_, at) => item(at + 1, "Number " + (at + 1), { year: 2000, tracks: 1 })) }

    function test_removing_keeps_search_and_place() {
        const all = many(80), page = pageWith(all)
        find(page, "number")
        findChild(page, "mixtapeSelection").take(20, Qt.NoModifier)
        const view = page.scrollView
        view.contentY = 900
        const at = view.contentY, one = row(page, "Number 20"), was = one.y
        page.change({ do: "remove", items: [15] })
        tell(all.filter(one => one.id !== 15))
        tryVerify(() => titles(page).includes("Number 20") && !titles(page).includes("Number 15"))
        compare([row(page, "Number 20"), one.y], [one, was], "what is in sight does not move")
        compare([view.contentY, tools(page).typed, findChild(page, "mixtapeSelection").ids], [at, "number", [21]])
        verify(page.scrollView === view, "nothing was made again")
    }

    // A thousand items that change in one place are not laid again one by one.
    function test_a_change_costs_what_it_touches_data() {
        const first = all => all.slice(1), front = all => [all[999]].concat(all.slice(0, 999)), back = all => all.slice(1).concat([all[0]])
        const third = all => all.filter((_, at) => at % 3 !== 1), block = all => all.filter((_, at) => at < 5 || at >= 405)
        const mixed = all => { const next = all.slice(); next.splice(0, 1); next.splice(500, 0, item(2000, "From elsewhere", {})); next.splice(700, 0, next.splice(20, 1)[0]); next[600] = Object.assign({}, next[600], { title: "Another name" }); return next }
        return [0, 26000].reduce((every, down) => every.concat([
            { tag: "the first is removed", to: first, most: 1 }, { tag: "and put back", from: first, to: all => all, most: 1 },
            { tag: "the first goes to the end", to: back, most: 1 }, { tag: "the last goes to the top", to: front, most: 1 },
            { tag: "one goes up a place", to: all => [all[1], all[0]].concat(all.slice(2)), most: 1 },
            { tag: "a block is removed", to: block, most: 1 }, { tag: "one of each three is removed", to: third, most: 333 },
            { tag: "one of each three is put back", from: third, to: all => all, most: 333 },
            { tag: "changed elsewhere", to: mixed, most: 3 }
        ].map(one => Object.assign({}, one, { tag: one.tag + " at " + down, down: down }))), []).concat([
            { tag: "the first card is removed", to: first, most: 1, view: "grid", down: 0 }, { tag: "the last card goes to the top", to: front, most: 1, view: "grid", down: 0 },
            { tag: "the first card is removed, from afar", to: first, most: 1, view: "grid", down: 26000 }
        ])
    }
    function test_a_change_costs_what_it_touches(data) {
        const all = many(1000), from = data.from ? data.from(all) : all, to = data.to(all), page = pageWith(from, {}, { view: data.view || "list" }), view = page.scrollView, rows = view.model
        if (data.down) view.contentY = view.originY + data.down
        waitForRendering(page)
        const seen = () => drawn(page).filter(one => one.y + one.height > view.contentY && one.y < view.contentY + view.height), top = seen()
        const told = top.map(one => ({ id: one.entry.id, row: one, y: Math.round(one.y - view.contentY) }))
        let operations = 0
        const count = () => operations++
        for (const change of [rows.rowsMoved, rows.rowsInserted, rows.rowsRemoved]) change.connect(count)
        tell(to)
        tryVerify(() => view.count === to.length && rows.get(0).entry.id === to[0].id && rows.get(to.length - 1).entry.id === to[to.length - 1].id)
        waitForRendering(page)
        const now = seen(), still = told.filter(one => now.some(row => row.entry.id === one.id))
        verify(still.length >= Math.min(5, told.length / 2), "what was in sight still is: " + still.length + " of " + told.length)
        verify(still.every(one => now.includes(one.row)), "and is not made again")
        if (data.down === 0) compare(view.contentY, view.originY, "at the top it stays there")
        else if (data.most < 100 && !data.view) compare(still.map(one => Math.round(one.row.y - view.contentY)), told.map(one => one.y), "and nothing moves under the eyes")
        compare(Array.from({ length: rows.count }, (_, at) => rows.get(at).entry.title), to.map(one => one.title))
        verify(operations <= data.most, "operations: " + operations)
    }

    Component { id: modelOf; MixtapeModel {} }
    // From nothing there is nothing to compare each one with.
    function test_laying_them_all_reads_each_once() {
        let read = 0
        const model = createTemporaryObject(modelOf, test)
        model.follow(Array.from({ length: 1000 }, (_, at) => ({ id: at + 1, toJSON: () => { read++; return at } })))
        compare([model.count, model.get(999).key, read], [1000, "1000", 1000])
    }
    // Looking for each of ten thousand among the others took seconds, with the
    // window stopped. Told against laying them, which no machine does faster.
    function test_a_change_of_very_many_takes_no_longer_than_laying_them() {
        const model = createTemporaryObject(modelOf, test), all = many(10000)
        const took = act => { const from = Date.now(); act(); return Date.now() - from }
        const laid = took(() => model.follow(all)), one = took(() => model.follow(all.slice(1))), back = took(() => model.follow(all))
        const named = took(() => MixtapeItems.shown(all, "", "name", [], []))
        console.info("ten thousand: laid", laid, "one less", one, "put back", back, "by name", named)
        verify(Math.max(one, back) < 2 * laid + 100, [laid, one, back])
        compare([model.count, model.get(0).key, model.get(9999).key], [10000, "1", "10000"])
    }
    function test_a_change_leaves_the_order_it_was_given() {
        let seed = 7, operations = 0
        const any = most => { seed = (seed * 48271) % 2147483647; return seed % most }
        const model = createTemporaryObject(modelOf, test), count = () => operations++, ids = () => Array.from({ length: model.count }, (_, at) => model.get(at).entry.id)
        for (const change of [model.rowsMoved, model.rowsInserted, model.rowsRemoved]) change.connect(count)
        for (let turn = 0; turn < 300; turn++) {
            const left = Array.from({ length: 12 }, (_, at) => at + 1).filter(() => any(3) > 0), next = [], was = ids()
            while (left.length > 0) next.push(left.splice(turn % 2 ? any(left.length) : 0, 1)[0])
            // The most that can stay, looked for the long way.
            const places = was.filter(id => next.includes(id)).map(id => next.indexOf(id)), runs = []
            places.forEach((place, at) => runs.push(1 + Math.max(0, ...runs.filter((_, before) => before < at && places[before] < place))))
            const gone = was.filter((id, at) => !next.includes(id) && (at === 0 || next.includes(was[at - 1]))).length
            operations = 0
            model.follow(next.map(id => ({ id: id, title: "Turn " + turn })))
            compare(Array.from({ length: model.count }, (_, at) => model.get(at).entry), next.map(id => ({ id: id, title: "Turn " + turn })))
            const most = gone + next.filter(id => !was.includes(id)).length + places.length - Math.max(0, ...runs)
            verify(operations <= most, operations + " of " + most + ": " + was + " -> " + next)
        }
    }

    function test_undo_brings_it_back() {
        const page = pageWith(road), bar = findChild(page, "mixtapeUndoBar")
        verify(!bar.visible)
        Mixtapes.undo = JSON.stringify({ do: "undo", id: 3, removed: [{ id: 3, position: 2, item: { title: "B2" } }] })
        verify(bar.visible)
        compare(bar.text, "Removed “B2”")
        waitForRendering(page)
        mouseClick(findChild(bar, "mixtapeUndo"))
        compare(Mixtapes.noted, [Mixtapes.undo], "as it was given: " + findChild(bar, "mixtapeUndo").mapToItem(page, 0, 0) + bar.mapToItem(page, 0, 0) + bar.width)
        Mixtapes.undo = JSON.stringify({ do: "undo", id: 3, removed: [{ item: { title: "a" } }, { item: { title: "b" } }] })
        compare(bar.text, "2 items removed")
        Mixtapes.undo = ""
        verify(!bar.visible, "something else was done")
    }

    // Moving.

    function drag(page, from, to) {
        const view = page.scrollView, one = row(page, from), other = row(page, to), start = one.mapToItem(view, 300, 20), end = other.mapToItem(view, 300, 20)
        mousePress(view, start.x, start.y)
        mouseMove(view, start.x, start.y + (end.y > start.y ? 15 : -15))
        mouseMove(view, end.x, end.y)
        return end
    }

    function test_drag_only_in_its_own_order() {
        const page = pageWith(road)
        const can = () => { const end = drag(page, titles(page)[0], titles(page)[1]), ghost = findChild(page, "mixtapeDragGhost"), did = every(page.scrollView.parent, one => one.dragging === true && one.held !== undefined).length > 0; mouseRelease(page.scrollView, end.x, end.y); return did }
        const moves = () => { const menu = menuOf(page, titles(page)[1]), on = menu.entries.filter(entry => entry.act === "up" || entry.act === "down").some(entry => entry.enabled); menu.close(); tryCompare(menu, "opened", false); return on }
        verify(can() && moves())
        order(page, "name")
        tryVerify(() => titles(page)[0] === "B2")
        verify(!can() && !moves(), "by name there is nowhere to move to")
        order(page, "custom")
        find(page, "b")
        verify(!can() && !moves(), "nor among those a search leaves")
        find(page, "")
        tools(page).look.set({ kinds: ["album"] })
        tryVerify(() => titles(page).length === 2)
        verify(!can() && !moves(), "nor among those a filter leaves")
        Mixtapes.noted = []
        tools(page).look.set({ kinds: [] })
        tryVerify(() => titles(page).length === 5)
        verify(can() && moves())
        compare(wrote().map(said => said.do), ["move_item"])
    }

    function test_a_drop_asks_for_that_place() {
        const page = pageWith(road)
        let end = drag(page, "B10", "B2")
        const line = findChild(page.scrollView.parent, "mixtapeDropLine")
        verify(line.visible)
        compare(Math.round(line.y + line.height / 2), Math.round(row(page, "B2").mapToItem(page.scrollView, 0, Metrics.rowPlaylist).y), "after the one it goes over")
        mouseRelease(page.scrollView, end.x, end.y)
        end = drag(page, "Late", "Song of rain")
        mouseRelease(page.scrollView, end.x, end.y)
        compare(Mixtapes.noted.map(said => JSON.parse(said)), [{ id: 3, do: "move_item", item: 1, to: 2 }, { id: 3, do: "move_item", item: 4, to: 1 }], "and neither opened")
        Mixtapes.noted = []
        end = drag(page, "B10", "B2")
        mouseMove(page.scrollView, -40, end.y)
        mouseRelease(page.scrollView, -40, end.y)
        compare(Mixtapes.noted, [], "out of the list it goes nowhere")
    }

    function test_held_at_the_edge_the_list_goes_on() {
        const page = pageWith(many(80)), view = page.scrollView, one = row(page, "Number 2"), start = one.mapToItem(view, 300, 20)
        mousePress(view, start.x, start.y)
        mouseMove(view, start.x, start.y + 15)
        mouseMove(view, start.x, view.height - 10)
        tryVerify(() => view.contentY > 600, 5000)
        mouseMove(view, start.x, view.height / 2)
        const to = view.indexAt(50, view.contentY + view.height / 2)
        mouseRelease(view, start.x, view.height / 2)
        compare(wrote(), [{ id: 3, do: "move_item", item: 2, to: to }])
        const at = view.contentY
        wait(80)
        compare(view.contentY, at, "and stops with it")
    }

    function test_keyboard_moves_an_item() {
        const page = pageWith(road), view = page.scrollView
        view.forceActiveFocus()
        compare(view.currentIndex, 0)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        compare(view.currentItem.entry.title, "B2")
        keyClick(Qt.Key_Up, Qt.AltModifier)
        compare(wrote(), [{ id: 3, do: "move_item", item: 3, to: 1 }])
        tell([road[0], road[2], road[1], road[3], road[4]])
        tryVerify(() => titles(page)[1] === "B2")
        compare([view.currentIndex, view.currentItem.entry.title], [1, "B2"], "the keys stay on it")
        keyClick(Qt.Key_Down, Qt.AltModifier)
        compare(wrote()[1], { id: 3, do: "move_item", item: 3, to: 2 })
        Mixtapes.noted = []
        keyClick(Qt.Key_Home)
        keyClick(Qt.Key_Up, Qt.AltModifier)
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_Down, Qt.AltModifier)
        compare([Mixtapes.noted, view.currentIndex], [[], 4], "past the ends there is nowhere")
        keyClick(Qt.Key_Return)
        compare(Mixtapes.noted, ["item:5"])
    }

    // The views.

    function test_the_cards_show_the_same_and_have_the_keys() {
        const page = pageWith(road, {}, { view: "grid" }), view = page.scrollView
        verify(view instanceof MixtapeCards)
        const cards = drawn(page)
        compare(cards.map(card => card.name), road.map(one => one.title))
        compare(cards.map(card => card.canPlay), [true, true, true, false, true])
        compare(cards[3].opacity, Metrics.disabledOpacity)
        compare(findChild(page, "mixtapeRowsHead").visible, false)
        keyClick(Qt.Key_Tab)
        let guard = 0
        while (!view.activeFocus && guard++ < 30) keyClick(Qt.Key_Tab)
        verify(view.activeFocus, "Tab reaches them")
        keyClick(Qt.Key_End)
        compare(view.currentIndex, 4)
        keyClick(Qt.Key_Home)
        keyClick(Qt.Key_Right)
        compare([view.currentIndex, view.currentItem.activeFocus], [1, true])
        keyClick(Qt.Key_Return)
        compare(Mixtapes.noted, ["item:2"])
        compare([view.Accessible.role, view.Accessible.name], [Accessible.List, "Road"])
        compare([over(cards[3]).Accessible.role, over(cards[3]).Accessible.name], [Accessible.Button, "Late, Playlist, The radio is turned off"])
        mouseClick(cards[2], 40, 40)
        cards[2].played()
        cards[2].menuAsked(5, 5)
        compare(Mixtapes.noted, ["item:2", "item:3", "play:3:[3]"])
        tryCompare(findChild(page, "mixtapeItemMenu"), "opened", true)
        findChild(page, "mixtapeItemMenu").close()
    }

    function test_the_list_of_collections_has_the_same_keys() {
        Mixtapes.keep([Mixtapes.mixtape(1, "Road", { count: 7 }), Mixtapes.mixtape(2, "Home"), Mixtapes.mixtape(3, "Sea")])
        const page = createTemporaryObject(indexOf, test), view = page.scrollView
        waitForRendering(page)
        verify(view instanceof MixtapeCards)
        view.forceActiveFocus()
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_Return)
        compare([Navigation.page, Navigation.selectedId], ["collection", 3])
        keyClick(Qt.Key_Home)
        compare(over(view.currentItem).Accessible.name, "Road, 7 items")
        compare(view.Accessible.name, "Collections")
        keyClick(Qt.Key_Menu)
        tryCompare(findChild(page, "mixtapeMenu"), "opened", true)
        findChild(page, "mixtapeMenu").close()
    }
    Component { id: indexOf; MixtapesScreen { width: 1100; height: 800 } }

    function test_an_expanded_album_lists_its_tracks() {
        Mixtapes.places = { 1: { screen: "album", id: 91, key: "", error: "" }, 4: { screen: "", id: 0, key: "", error: "The radio is turned off" } }
        const page = pageWith(road, {}, { view: "expanded" }), one = row(page, "B10")
        const folds = title => findChild(row(page, title), "mixtapeRowFold")
        compare(["B10", "Song of rain", "B2", "Late", "New ones"].map(title => folds(title).visible), [true, false, true, true, false])
        compare(one.height, Metrics.rowPlaylist, "each starts closed")
        compare(findChild(one, "mixtapeTracks"), null, "and asks for nothing")
        mouseClick(folds("B10"))
        tryVerify(() => findChild(one, "mixtapeTracks") !== null)
        compare(Mixtapes.noted, [], "the arrow does not open its page")
        const tracks = findChild(one, "mixtapeTracks"), detail = findChild(one, "mixtapeDetail")
        compare([tracks.kind, detail.albumId], ["album", 91])
        for (const title of ["One", "Two"]) tracks.append({ trackId: tracks.count + 1, rowKind: 0, number: tracks.count + 1, title: title, artist: "Ana", album: "B10", duration: "3:00", available: true, playing: false, selected: false })
        tryVerify(() => one.height > Metrics.rowPlaylist * 2)
        verify(!findChild(one, "mixtapeExpandedSaid").visible)
        tryVerify(() => row(page, "Song of rain").y >= one.y + one.height, 1000, "the next one goes below them")
        mouseClick(folds("Late"))
        tryVerify(() => findChild(row(page, "Late"), "mixtapeExpandedSaid") !== null)
        compare(findChild(row(page, "Late"), "mixtapeExpandedSaid").text, "The radio is turned off")
        mouseClick(folds("B10"))
        tryCompare(one, "height", Metrics.rowPlaylist)
        findChild(page, "mixtapeSelection").take(0, Qt.NoModifier)
        verify(!folds("B10").visible && findChild(one, "mixtapeRowCheck").visible, "one that opens says it is chosen too")
    }

    function test_an_expanded_playlist_is_read_as_one() {
        Mixtapes.places = { 4: { screen: "playlist", id: 21, key: "", error: "" } }
        const page = pageWith(road, {}, { view: "expanded" }), one = row(page, "Late")
        page.scrollView.forceActiveFocus()
        page.scrollView.currentIndex = 3
        keyClick(Qt.Key_Right)
        tryVerify(() => findChild(one, "mixtapeTracks") !== null)
        compare([findChild(one, "mixtapeTracks").kind, findChild(one, "mixtapeTracks").albumId], ["playlist", 21])
        keyClick(Qt.Key_Left)
        tryVerify(() => one.height === Metrics.rowPlaylist)
    }

    function unfold(page, title) {
        const one = row(page, title)
        mouseClick(findChild(one, "mixtapeRowFold"))
        tryVerify(() => findChild(one, "mixtapeTracks") !== null)
        return one
    }
    function fill(one, count) {
        const tracks = findChild(one, "mixtapeTracks")
        for (let at = 0; at < count; at++) tracks.append({ trackId: at + 1, rowKind: 0, number: at + 1, title: "Song " + at, artist: "Ana", album: "B10", duration: "3:00", available: true, playing: false, selected: false })
        tryVerify(() => one.height > Metrics.rowPlaylist + count * 20)
        return tracks
    }

    function test_an_expanded_one_says_what_its_source_did() {
        Mixtapes.places = { 1: { screen: "album", id: -91, key: "", error: "" }, 3: { screen: "album", id: 12, key: "", error: "" } }
        const page = pageWith(road, {}, { view: "expanded" }), one = unfold(page, "B10"), detail = findChild(one, "mixtapeDetail"), said = findChild(one, "mixtapeExpandedSaid")
        compare(said.text, "Loading…", "nobody said anything yet")
        detail.found = true
        detail.info = "Reading it from The radio…"
        compare(said.text, "Reading it from The radio…")
        detail.info = "The radio could not be reached"
        compare(said.text, "The radio could not be reached", "it does not go on waiting")
        detail.info = ""
        compare(said.text, "No tracks", "it answered, with none")
        fill(one, 2)
        verify(!said.visible)
        const other = unfold(page, "B2")
        findChild(other, "mixtapeDetail").found = true
        compare(findChild(other, "mixtapeExpandedSaid").text, "No tracks")
    }

    function test_a_playlist_of_a_plugin_has_the_columns_of_one() {
        Mixtapes.places = { 1: { screen: "album", id: -91, key: "", error: "" }, 4: { screen: "album", id: -92, key: "", error: "" } }
        const page = pageWith(road, {}, { view: "expanded" }), list = title => findChild(unfold(page, title), "mixtapeTrackList")
        compare((one => [one.showAlbum, one.showArt, one.sourcePlaylistArt])(list("B10")), [false, false, false])
        compare((one => [one.showAlbum, one.showArt, one.sourcePlaylistArt])(list("Late")), [true, true, true])
    }

    function test_among_the_tracks_of_one_the_keys_are_theirs() {
        Mixtapes.places = { 1: { screen: "album", id: 91, key: "", error: "" } }
        const page = pageWith(road, {}, { view: "expanded" }), view = page.scrollView, one = unfold(page, "B10")
        fill(one, 6)
        const list = findChild(one, "mixtapeTrackList")
        list.forceActiveFocus()
        verify(list.activeFocus)
        const at = key => { keyClick(key); return [list.cursorRow, view.currentIndex, list.activeFocus] }
        compare([at(Qt.Key_End), at(Qt.Key_Up), at(Qt.Key_Home), at(Qt.Key_Down), at(Qt.Key_Down)], [[5, 0, true], [4, 0, true], [0, 0, true], [1, 0, true], [2, 0, true]])
        keyClick(Qt.Key_Down, Qt.AltModifier)
        compare([Mixtapes.noted, view.currentIndex, list.cursorRow], [[], 0, 2], "nor is one moved from there")
        view.currentItem.forceActiveFocus()
        findChild(one, "mixtapeTracks").select(0, 0)
        view.forceActiveFocus()
    }

    function test_an_opened_one_keeps_its_height_until_its_tracks_are_back() {
        Mixtapes.places = { 3: { screen: "album", id: 91, key: "", error: "" } }
        const page = pageWith(road.concat(many(80).map(one => Object.assign(one, { id: one.id + 100 }))), {}, { view: "expanded" }), view = page.scrollView
        const one = unfold(page, "B2")
        fill(one, 12)
        waitForRendering(page)
        const height = one.height
        view.contentY = view.originY + 3500
        tryVerify(() => !row(page, "B2"), 1000, "it is far away")
        wait(50)
        view.contentY = view.originY
        tryVerify(() => row(page, "B2"))
        const back = row(page, "B2")
        compare([findChild(back, "mixtapeTracks").count, back.height], [0, height])
        fill(back, 12)
        tryCompare(back, "height", height)
        mouseClick(findChild(back, "mixtapeRowFold"))
        tryCompare(back, "height", Metrics.rowPlaylist)
        unfold(page, "B2")
        verify(back.height < height, "opened again it is new")
    }

    // Its source may take a while, or not answer.
    function test_an_opened_one_keeps_its_height_while_its_source_reads_it() {
        Mixtapes.places = { 3: { screen: "album", id: -91, key: "", error: "" } }
        const page = pageWith(road.concat(many(80).map(one => Object.assign(one, { id: one.id + 100 }))), {}, { view: "expanded" }), view = page.scrollView
        fill(unfold(page, "B2"), 12)
        waitForRendering(page)
        const height = row(page, "B2").height
        view.contentY = view.originY + 3500
        tryVerify(() => !row(page, "B2"), 1000, "it is far away")
        wait(50)
        view.contentY = view.originY
        tryVerify(() => row(page, "B2"))
        const back = row(page, "B2"), detail = findChild(back, "mixtapeDetail"), said = findChild(back, "mixtapeExpandedSaid")
        // What it tells changes with what its source does.
        const tells = (reading, info) => { Mixtapes.awaited = reading ? [-91] : []; detail.info = info }
        detail.selectedId = -91
        tells(true, "Reading it from The radio…")
        detail.found = true
        wait(50)
        compare([said.text, said.visible, back.height], ["Reading it from The radio…", true, height])
        tells(false, "The radio could not be reached")
        tryCompare(back, "height", Metrics.rowPlaylist + said.height + Metrics.gap8 * 2)
        compare(said.text, "The radio could not be reached")
    }

    function test_an_opened_one_that_comes_back_with_none_lets_its_height_go_data() {
        return [
            { tag: "its source failed", what: "The radio could not be reached", then: (one, detail) => detail.info = "The radio could not be reached" },
            { tag: "it has none now", what: "No tracks", then: () => {} },
            { tag: "it is turned off", what: "The radio is turned off", off: true, then: () => {} }
        ]
    }
    function test_an_opened_one_that_comes_back_with_none_lets_its_height_go(data) {
        Mixtapes.places = { 3: { screen: "album", id: -91, key: "", error: "" } }
        const page = pageWith(road.concat(many(80).map(one => Object.assign(one, { id: one.id + 100 }))), {}, { view: "expanded" }), view = page.scrollView
        fill(unfold(page, "B2"), 12)
        waitForRendering(page)
        const height = row(page, "B2").height, away = () => {
            view.contentY = view.originY + 3500
            tryVerify(() => !row(page, "B2"), 1000, "it is far away")
            wait(50)
            if (data.off) Mixtapes.places = { 3: { screen: "", id: 0, key: "", error: data.what } }
            view.contentY = view.originY
            tryVerify(() => row(page, "B2"))
            return row(page, "B2")
        }
        const back = away(), detail = findChild(back, "mixtapeDetail"), said = findChild(back, "mixtapeExpandedSaid")
        if (!data.off) compare(back.height, height, "nobody said anything yet")
        data.then(back, detail)
        detail.found = true
        tryCompare(back, "height", Metrics.rowPlaylist + said.height + Metrics.gap8 * 2)
        compare(said.text, data.what)
        const low = back.height
        compare(away().height, low, "and it does not come back high")
    }

    function test_one_that_leaves_the_library_while_it_is_open_says_so() {
        // The library changes and nobody tells: where it opens is asked again.
        const places = { 1: { screen: "album", id: 91, key: "", error: "" } }
        Mixtapes.places = places
        const page = pageWith(road, {}, { view: "expanded" }), one = unfold(page, "B10"), detail = findChild(one, "mixtapeDetail"), said = findChild(one, "mixtapeExpandedSaid")
        detail.found = true
        fill(one, 2)
        places[1] = { screen: "", id: 0, key: "", error: "It is not in your library now" }
        findChild(one, "mixtapeTracks").clear()
        detail.found = false
        tryCompare(said, "text", "It is not in your library now")
        tryCompare(one, "height", Metrics.rowPlaylist + said.height + Metrics.gap8 * 2)
    }

    function test_playing_from_an_opened_one_ends_the_way_back_data() {
        return [["play", tracks => tracks.play(0)], ["queue", tracks => tracks.queue(0)], ["a group", tracks => tracks.groupAction(0, "next", "")]].map(one => ({ tag: one[0], act: one[1] }))
    }
    function test_playing_from_an_opened_one_ends_the_way_back(data) {
        Mixtapes.places = { 1: { screen: "album", id: 91, key: "", error: "" } }
        const page = pageWith(road, {}, { view: "expanded" }), tracks = fill(unfold(page, "B10"), 2), bar = findChild(page, "mixtapeUndoBar")
        Mixtapes.undo = JSON.stringify({ do: "undo", id: 3, removed: [{ id: 3, position: 2, item: { title: "B2" } }] })
        verify(bar.visible)
        tracks.select(1, 0)
        verify(bar.visible, "choosing one is nothing yet")
        data.act(tracks)
        verify(!bar.visible)
    }

    function test_tab_goes_as_the_page_is_seen_data() { return [{ tag: "list" }, { tag: "grid" }] }
    function test_tab_goes_as_the_page_is_seen(data) {
        const page = pageWith(road, {}, { view: data.tag }), view = page.scrollView, names = []
        findChild(page, "mixtapeHero").forceActiveFocus()
        for (let press = 0; press < 40 && !view.activeFocus; press++) {
            keyClick(Qt.Key_Tab)
            for (const name of ["mixtapeMix", "mixtapeSort", "mixtapeFilter", "mixtapeSearch"]) { const piece = findChild(page, name); if (!names.includes(name) && every(piece, one => one.activeFocus).length > 0) names.push(name) }
        }
        verify(view.activeFocus)
        compare(names, ["mixtapeMix", "mixtapeSort", "mixtapeFilter", "mixtapeSearch"], "what is over the rows comes before them")
        const top = findChild(page, "mixtapeTools"), at = top.mapToItem(page, 40, 10)
        mouseClick(page, at.x, at.y)
        compare(Mixtapes.noted, ["mix:3"], "and is still over them")
    }

    function test_only_what_is_in_sight_is_made_data() { return [{ tag: "list" }, { tag: "grid" }, { tag: "expanded" }] }
    function test_only_what_is_in_sight_is_made(data) {
        const page = pageWith(many(1000), {}, { view: data.tag }), made = () => every(page.scrollView.contentItem, one => one.entry !== undefined && one.index !== undefined).length
        compare(page.scrollView.count, 1000)
        verify(made() < 60, "made of a thousand: " + made())
        page.scrollView.positionViewAtEnd()
        waitForRendering(page)
        verify(made() > 0 && made() < 80, "and at the end: " + made())
        console.info("of 1000, as " + data.tag + ", are made", made())
    }

    function test_the_look_is_kept_for_each_one_and_forgotten_with_it() {
        const page = pageWith(road)
        findChild(page, "mixtapeView").activated(1)
        tryVerify(() => page.scrollView instanceof MixtapeCards)
        compare(page.scrollScope, "grid")
        order(page, "name-desc")
        const menu = findChild(page, "mixtapeFilters")
        compare(menu.entries.filter(entry => !entry.separator).map(entry => entry.text), ["Type", "Album", "Track", "Playlist", "Smart playlist", "Source", "Chilpa", "Local library", "The radio", "Clear filters"])
        menu.chosen(1)
        menu.chosen(menu.entries.findIndex(entry => entry.text === "Local library"))
        tryVerify(() => titles(page).join() === "B10,B2")
        compare(findChild(page, "mixtapeFilter").text, "2 filters")
        find(page, "b1")
        compare(JSON.parse(SettingsModel.kept("ui.collections.3")), { view: "grid", order: "name-desc", kinds: ["album"], sources: ["local:default"] })
        const again = pageWith(road)
        tryVerify(() => titles(again).join() === "B10,B2")
        compare(tools(again).typed, "", "what was typed is of a visit")
        findChild(again, "mixtapeFilters").chosen(findChild(again, "mixtapeFilters").entries.findIndex(entry => entry.clear))
        tryVerify(() => titles(again).length === 5)
        createTemporaryObject(hostOf, test)
        Mixtapes.removed(3)
        compare(SettingsModel.kept("ui.collections.3"), "")
    }

    function test_a_filter_whose_last_item_is_gone_hides_nothing() {
        const page = pageWith(road.slice(0, 3), {}, { kinds: [], sources: ["plugin:radio"] })
        compare(titles(page).length, 3)
        compare(findChild(page, "mixtapeFilter").text, "Filter")
    }

    function test_no_match_says_so() {
        const page = pageWith(road), said = findChild(page, "mixtapeNothing")
        verify(!said.visible)
        find(page, "nobody")
        tryCompare(said, "visible", true)
        compare(said.text, "No results found")
        verify(tools(page).visible, "the search stays to be changed")
        find(page, "")
        tryCompare(said, "visible", false)
    }

    function test_an_empty_one_says_so() {
        const page = pageWith([])
        verify(findChild(page, "mixtapeNothing").visible)
        compare(findChild(page, "mixtapeNothing").text, "No items yet. Add records, tracks and playlists from their menus.")
        verify(!tools(page).visible && !findChild(page, "mixtapeHero").canPlay)
    }

    // Choosing several.

    function test_choosing_follows_what_is_seen() {
        const page = pageWith(road), selection = findChild(page, "mixtapeSelection"), bar = findChild(page, "mixtapeSelectionBar")
        order(page, "name")
        tryVerify(() => titles(page).join() === "B2,B10,Late,New ones,Song of rain")
        press(page, "B10", Qt.ControlModifier)
        press(page, "New ones", Qt.ShiftModifier)
        compare([selection.ids, Mixtapes.noted], [[1, 4, 5], []])
        verify(bar.visible)
        waitForRendering(page)
        compare(bar.text, "3 selected")
        press(page, "Late")
        compare(selection.ids, [1, 5], "a click takes one off")
        for (const name of ["Queue", "Next", "Later", "Collect", "Remove"]) mouseClick(findChild(bar, "mixtapeChosen" + name))
        compare(Mixtapes.noted.slice(0, 4), ["queue:3:[1,5]", "next:3:[1,5]", "later:3:[1,5]", "ask:items:[1,5]"])
        compare(wrote(), [{ id: 3, do: "remove", items: [1, 5] }])
        find(page, "b")
        tryVerify(() => titles(page).join() === "B2,B10")
        compare(selection.ids, [1], "one out of sight is not acted on")
        keyClick(Qt.Key_A, Qt.ControlModifier)
        compare(selection.ids, [3, 1])
        keyClick(Qt.Key_Escape)
        verify(!selection.active && !bar.visible)
    }

    function test_the_menu_of_one_chosen_is_of_all_of_them() {
        const page = pageWith(road)
        findChild(page, "mixtapeSelect").clicked()
        press(page, "B10")
        press(page, "Late")
        const menu = menuOf(page, "Late")
        compare(lines(menu), ["play", "queue", "next", "later", "collect", "remove"])
        verify(menu.entries[0].enabled, "one of them plays")
        choose(menu, "queue")
        compare(Mixtapes.noted, ["queue:3:[1,4]"])
        const other = menuOf(page, "B2")
        choose(other, "next")
        compare(Mixtapes.noted[1], "next:3:[3]", "one that is not chosen is itself")
    }

    function test_cards_are_chosen_too() {
        const page = pageWith(road, {}, { view: "grid" }), selection = findChild(page, "mixtapeSelection"), cards = drawn(page)
        mouseClick(cards[1], 60, 60, Qt.LeftButton, Qt.ControlModifier)
        compare([selection.ids, Mixtapes.noted], [[2], []])
        mouseClick(cards[3], 60, 60, Qt.LeftButton, Qt.ShiftModifier)
        compare(selection.ids, [2, 3, 4])
        mouseClick(cards[2], 60, 60)
        compare(selection.ids, [2, 4])
        compare(cards.map(card => findChild(card, "mixtapeCardCheck").glyph === Icons.circleCheckFilled), [false, true, false, true, false])
    }

    // The mix.

    function mixOf(page) {
        mouseClick(findChild(page, "mixtapeMix"))
        const mixer = findChild(page, "mixtapeMixLoader").item
        tryCompare(mixer, "opened", true)
        return mixer
    }
    function part(mixer, name) { return findChild(mixer.contentItem, "mixtapeMix" + name) }

    function test_the_mix_says_what_it_can_do_and_plays() {
        const page = pageWith(road)
        verify(!findChild(page, "mixtapeMixLoader").active, "nothing of it is made before")
        const mixer = mixOf(page)
        compare(Mixtapes.noted, ["mix:3"])
        verify(part(mixer, "Counting").visible && !part(mixer, "Play").enabled)
        Mixtapes.mixReady(JSON.stringify({ ticket: 8, distinct: 173, sizes: [50, 100, 173], missed: 2, error: "" }))
        verify(!part(mixer, "Counting").visible)
        compare(part(mixer, "Counted").text, "173 songs to choose from")
        compare(part(mixer, "Missed").text, "2 items could not be read")
        compare(part(mixer, "Warning").text, "This replaces the queue.")
        compare(part(mixer, "Size").options, ["50", "100", "All (173)"])
        compare(part(mixer, "Size").value, "50")
        part(mixer, "Size").picked("100")
        compare(part(mixer, "Play").text, "Play mix")
        mouseClick(part(mixer, "Play"))
        tryCompare(mixer, "opened", false)
        compare(Mixtapes.noted.slice(0, 2), ["mix:3", "playMix:8:100"])
    }

    function test_closing_the_mix_drops_it_data() {
        return [{ tag: "with its button", close: mixer => mouseClick(part(mixer, "Cancel")) }, { tag: "with Escape", close: () => keyClick(Qt.Key_Escape) },
            { tag: "with a press outside", close: () => mouseClick(test, 5, 5) }, { tag: "leaving the page", close: (mixer, page) => page.parent.destroy() }]
    }
    function test_closing_the_mix_drops_it(data) {
        for (const ticket of [0, 8]) {
            const page = pageWith(road), mixer = mixOf(page)
            if (ticket) Mixtapes.mixReady(JSON.stringify({ ticket: ticket, distinct: 3, sizes: [3], missed: 0, error: "" }))
            Mixtapes.noted = []
            data.close(mixer, page)
            tryVerify(() => Mixtapes.noted.includes("dropMix:" + ticket), 1000, "zero is the one still being counted")
            compare(Mixtapes.noted.filter(said => said.startsWith("dropMix")).length, 1)
        }
    }

    function test_a_mix_with_nothing_in_it_says_why() {
        const page = pageWith(road), mixer = mixOf(page)
        Mixtapes.mixReady(JSON.stringify({ ticket: 9, distinct: 0, sizes: [], missed: 5, error: "Nothing in it can be played." }))
        compare(part(mixer, "Error").text, "Nothing in it can be played.")
        verify(!part(mixer, "Play").enabled && !part(mixer, "Warning").visible)
        compare(part(mixer, "Cancel").text, "Close")
        mixer.close()
        tryCompare(mixer, "opened", false)
        const again = mixOf(page)
        verify(part(again, "Counting").visible && !part(again, "Error").visible, "another one begins anew")
        Mixtapes.refused("The collection could not be read")
        tryCompare(again, "opened", false)
    }

    // The heading, its menu and its cover.

    function test_the_heading_goes_up_with_the_rows() {
        const page = pageWith(many(60)), hero = findChild(page, "mixtapeHero"), top = Metrics.contentTop
        compare(hero.mapToItem(page, 0, 0).y, top)
        tryVerify(() => row(page, "Number 1").mapToItem(page, 0, 0).y > hero.height, 1000, "the rows begin below it")
        const first = row(page, "Number 1").mapToItem(page, 0, 0).y
        page.scrollView.contentY += 100
        compare([hero.mapToItem(page, 0, 0).y, row(page, "Number 1").mapToItem(page, 0, 0).y], [top - 100, first - 100])
        page.scrollView.positionViewAtBeginning()
        const height = hero.height
        tell(many(60), { description: "One line\nand another\nand one more\nand one more\n".repeat(3), name: "A name that takes several lines of the heading ".repeat(8) })
        tryVerify(() => hero.height > height)
        tryVerify(() => hero.mapToItem(page, 0, 0).y === Metrics.contentTop, 1000, "it grew, and is still seen whole")
        tryVerify(() => row(page, "Number 1").mapToItem(page, 0, 0).y >= hero.height)
    }

    function test_the_menu_of_its_page() {
        const page = pageWith(road, { cover: "/a.jpg" }), menu = findChild(page, "mixtapeMenu")
        const asked = createTemporaryObject(spyOf, test, { signalName: "describeAsked" })
        mouseClick(findChild(page, "playlistActions"))
        tryCompare(menu, "opened", true)
        const pick = act => menu.chosen(menu.entries.findIndex(entry => entry.act === act))
        for (const act of ["next", "later", "queue"]) pick(act)
        pick("describe")
        pick("cover")
        pick("uncover")
        compare(asked.signalArguments[0][0], 3)
        compare(Mixtapes.noted.slice(0, 4), ["next:3:[]", "later:3:[]", "queue:3:[]", "cover:3"])
        compare(wrote(), [{ id: 3, do: "cover", path: "" }])
        menu.close()
        tell(road)
        mouseClick(findChild(page, "playlistActions"))
        compare(menu.entries.find(entry => entry.act === "uncover").enabled, false, "there is none to remove")
        menu.close()
    }

    function test_editing_the_description_begins_there() {
        Mixtapes.keep([Mixtapes.mixtape(3, "Road", { description: "Long ones" })])
        const host = createTemporaryObject(hostOf, test)
        Mixtapes.describeAsked(3)
        const editor = findChild(host, "mixtapeEditorLoader").item
        tryCompare(editor, "opened", true)
        tryVerify(() => findChild(editor.contentItem, "mixtapeDescription").editing)
        editor.close()
    }

    function test_without_a_cover_maker_nothing_offers_it() {
        const page = pageWith(road), menu = findChild(page, "mixtapeMenu")
        menu.coverMaker = createTemporaryObject(makerOf, test, { here: false })
        menu.show(page.said, 0, 0)
        verify(!lines(menu).includes("makeCover"))
        menu.close()
    }

    function test_the_cover_maker_is_asked_from_the_menu() {
        const page = pageWith(road), menu = findChild(page, "mixtapeMenu"), maker = createTemporaryObject(makerOf, test)
        menu.coverMaker = maker
        const text = () => { menu.show(page.said, 0, 0); const said = menu.entries.find(entry => entry.act === "makeCover").text; menu.close(); return said }
        compare(text(), "Create cover…")
        maker.mine = [3]
        compare(text(), "Edit cover…")
        menu.chosen(menu.entries.findIndex(entry => entry.act === "makeCover"))
        compare(maker.asked, [3])
        verify(lines(menu).includes("cover") && lines(menu).includes("uncover"), "a picture of the listener's is still one")
    }

    function test_a_cover_made_elsewhere_is_read_again() {
        const page = pageWith(many(80)), host = createTemporaryObject(hostOf, test), maker = createTemporaryObject(makerOf, test)
        host.coverMaker = maker
        find(page, "number")
        findChild(page, "mixtapeSelection").take(3, Qt.NoModifier)
        page.scrollView.contentY = 700
        maker.rev++
        compare(Mixtapes.noted, ["renew"], "once, whoever shows it")
        tell(many(80), { cover: "/made.png" })
        compare(page.said.cover, "/made.png")
        compare([page.scrollView.contentY, tools(page).typed, findChild(page, "mixtapeSelection").ids], [700, "number", [4]])
    }

    // The widths.

    function test_what_an_item_is_fits_its_column_data() { return ["en", "es", "pt", "fr", "nl", "de", "ru", "ja", "zh_TW"].map(tag => ({ tag: tag })) }
    function test_what_an_item_is_fits_its_column(data) {
        I18n.choose(data.tag)
        const page = pageWith(road.map(one => Object.assign({}, one, { label: I18n.tr(one.label) })))
        const kinds = every(page, one => one.objectName === "mixtapeRowKind")
        compare(kinds.length, 5)
        for (const kind of kinds) verify(!kind.truncated, kind.text + " is cut")
    }
    function test_the_columns_give_way_to_the_title_data() { return [420, 620, 760, 940, 1100, 1600].map(width => ({ tag: String(width), width: width })) }
    function test_the_columns_give_way_to_the_title(data) {
        const page = pageWith(road.concat([item(9, "A title much longer than any column would ever have room for, in several words ".repeat(3))]))
        page.parent.width = data.width
        waitForRendering(page)
        const one = drawn(page)[0], room = page.width - Metrics.contentHorizontalMargins
        verify(findChild(one, "mixtapeRowTitle").width >= Math.min(room / 3, 200), "the title: " + findChild(one, "mixtapeRowTitle").width)
        const cells = every(one, piece => piece.visible && piece.width > 0 && (piece.column !== undefined || piece.objectName === "mixtapeRowTitle" || piece.objectName === "mixtapeRowSource")).map(piece => { const at = piece.mapToItem(one, 0, 0).x; return [at, at + piece.width] }).sort((a, b) => a[0] - b[0])
        for (const cell of cells) verify(cell[1] <= room - Metrics.button32, "inside the row: " + cell)
        const bar = tools(page)
        for (const piece of every(bar, one => one.visible && one.width > 0 && one.objectName.startsWith("mixtape"))) verify(piece.mapToItem(bar, piece.width, 0).x <= bar.width + 0.5, piece.objectName + " fits at " + data.width)
        const tops = ["mixtapeMix", "mixtapeSort", "mixtapeFilter", "mixtapeSelect", "mixtapeView"].map(name => findChild(bar, name).mapToItem(bar, 0, 0).y)
        compare(tops.some(y => y > Metrics.pillHeight), data.width < 620, "one line where there is room for one")
        compare(bar.beside, data.width > 700, "and the search in it")
    }

    // An upgrade of the library ends with the window already built.

    function test_a_page_that_could_not_be_read_is_read_when_the_library_is() {
        const route = createTemporaryObject(routeOf, test), page = findChild(route, "one"), opened = () => Mixtapes.noted.filter(said => said === "open:3").length
        compare(opened(), 1)
        Mixtapes.page = JSON.stringify({ id: 0, items: [], error: "The library is not ready" })
        verify(findChild(page, "mixtapeUnread").visible)
        wait(20)
        compare(opened(), 1, "it is not asked again by itself")
        Library.rev++
        tryVerify(() => opened() === 2)
        tell(road)
        tryVerify(() => drawn(page).length === 5)
        Library.rev++
        Library.rev++
        wait(20)
        compare(opened(), 2, "one that was read stays as it is")
    }

    // As the window does it (PageTransition).
    Component { id: placesOf; ScrollMemory { property var page: null; viewport: page?.scrollView ?? null; key: "one visit" + (page?.scrollScope ?? "") } }

    function test_come_back_to_it_is_where_it_was() {
        const at = view => view.contentY - view.originY
        Visit.kept = ({})
        Visit.place("one visitlist", 700)
        const route = createTemporaryObject(routeOf, test), page = findChild(route, "one")
        createTemporaryObject(placesOf, test, { page: page })
        wait(50)
        tell(many(60))
        tryVerify(() => page.scrollView && Math.round(at(page.scrollView)) === 700)
        verify(!page.atTop)
        // Each view has a place of its own.
        findChild(page, "mixtapeView").activated(1)
        tryVerify(() => page.scrollView && page.scrollView.objectName === "mixtapeCards" && drawn(page).length > 0)
        compare(Math.round(at(page.scrollView)), 0)
        findChild(page, "mixtapeView").activated(0)
        tryVerify(() => page.scrollView && page.scrollView.objectName !== "mixtapeCards" && Math.round(at(page.scrollView)) === 700)
    }

    function test_a_page_left_before_its_rows_are_laid() {
        failOnWarning(/TypeError|ReferenceError/)
        const holder = createTemporaryQmlObject("import QtQuick; Loader {}", test)
        holder.sourceComponent = routeOf
        tell(road)
        holder.active = false
        wait(20)
    }

    function test_a_page_that_could_not_be_read_can_be_asked_for_again() {
        const route = createTemporaryObject(routeOf, test), page = findChild(route, "one")
        Mixtapes.page = JSON.stringify({ id: 0, items: [], error: "The library is locked" })
        waitForRendering(route)
        mouseClick(findChild(page, "mixtapeRetry"))
        compare(Mixtapes.noted.filter(said => said === "open:3").length, 2)
        tell(road)
        tryVerify(() => drawn(page).length === 5)
        verify(!findChild(page, "mixtapeUnread").visible)
    }

    function test_a_page_whose_failure_arrives_after_the_library_did() {
        const route = createTemporaryObject(routeOf, test), page = findChild(route, "one"), opened = () => Mixtapes.noted.filter(said => said === "open:3").length
        Library.rev++
        Mixtapes.page = JSON.stringify({ id: 0, items: [], error: "The library is not ready" })
        tryVerify(() => opened() === 2)
        Mixtapes.page = JSON.stringify({ id: 0, items: [], error: "The library is not ready" })
        wait(20)
        compare(opened(), 2, "and once")
    }

    function test_the_list_that_could_not_be_read_is_read_when_the_library_is() {
        Mixtapes.keep([Mixtapes.mixtape(1, "Road")])
        Mixtapes.tally.held = "The library is not ready"
        const page = createTemporaryObject(indexOf, test)
        verify(page.error !== "")
        Mixtapes.tally.held = ""
        verify(page.error !== "", "nothing told it")
        Library.rev++
        tryCompare(page, "error", "")
        compare(page.all.length, 1)
        const asked = Mixtapes.tally.catalog
        Library.rev++
        wait(20)
        compare(Mixtapes.tally.catalog, asked, "one that was read is not read again")
    }

    // The switch.

    function test_off_loads_nothing_of_it() {
        Prefs.collectionsOn = false
        const off = createTemporaryObject(windowHostOf, test)
        wait(20)
        verify(findChild(off, "mixtapesHostLoader").item === null)
        Mixtapes.describeAsked(3)
        compare([Mixtapes.noted, findChild(off, "mixtapeEditorLoader")], [[], null])
        Prefs.collectionsOn = true
        const on = createTemporaryObject(windowHostOf, test)
        tryVerify(() => findChild(on, "mixtapesHostLoader").item !== null)
    }
    Component { id: windowHostOf; SmartLists.SmartListsHost {} }
}
