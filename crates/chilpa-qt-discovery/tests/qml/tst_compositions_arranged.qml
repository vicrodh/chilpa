import QtQuick
import QtTest
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../../qml/Screens"

TestCase {
    id: test
    name: "CompositionsArranged"
    when: windowShown
    visible: true
    width: 1300
    height: 780

    Component { id: maker; DiscoveryScreen { width: 1300; height: 780 } }

    function init() {
        failOnWarning(/ReferenceError|TypeError|Binding loop|invalid context/)
        Visit.kept = ({})
        Navigation.went = []
        SettingsModel.keep("ui.compositions.group", "")
    }
    function cleanup() { SettingsModel.keep("ui.compositions.group", "") }
    function open(properties) {
        const page = createTemporaryObject(maker, this, properties)
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        return {page: page, model: model}
    }
    function person(kind) { return {mode: kind + "s", routeKey: JSON.stringify({kind: kind, name: "Someone"})} }
    function asked(model) { return JSON.parse(model.requests[model.requests.length - 1].options) }
    readonly property string none: JSON.stringify({items: [], total: 0, works: 0})
    readonly property string one: JSON.stringify({items: [{kind: "work", name: "Suite", work: "s", composers: ["Someone"], recordings: 1}], total: 1, works: 1})

    function test_a_person_without_compositions_opens_on_the_albums_data() {
        return [{tag: "composer", kind: "composer", albums: 1}, {tag: "conductor", kind: "conductor", albums: 2}, {tag: "ensemble", kind: "ensemble", albums: 2}, {tag: "soloist", kind: "soloist", albums: 2}]
    }
    function test_a_person_without_compositions_opens_on_the_albums(data) {
        const empty = open(person(data.kind))
        compare(empty.page.tab, 0)
        empty.model.document = none
        tryCompare(empty.page, "tab", data.albums)
        const tabs = findChild(empty.page, "discoveryTabs")
        compare(tabs.options[tabs.current].text, "Albums")
        // Compositions are still one click away, and stay open once chosen.
        tabs.activated(0)
        tryVerify(() => !empty.page.queryPending)
        wait(50)
        compare(empty.page.tab, 0)
    }
    function test_a_person_with_compositions_stays_on_them() {
        const full = open(person("composer"))
        full.model.document = one
        tryVerify(() => !full.page.queryPending)
        compare(full.page.tab, 0)
        findChild(full.page, "discoverySearch").text = "nothing like it"
        tryVerify(() => full.model.requests.length > 1)
        full.model.document = none
        wait(50)
        compare(full.page.tab, 0, "a search without matches is no reason to leave")
    }
    function test_back_returns_to_the_tab_it_left() {
        const first = open(person("composer"))
        first.model.document = none
        tryCompare(first.page, "tab", 1)
        first.page.changeTab(2)
        first.page.destroy(); wait(1)
        const again = createTemporaryObject(maker, this, person("composer"))
        compare(again.tab, 2)
    }
    function test_compositions_offer_their_own_orders() {
        const list = open({mode: "compositions"})
        const sort = findChild(list.page, "discoverySort")
        compare(sort.options.map(option => option.value), ["name", "composer", "catalogue", "recordings"])
        sort.picked("recordings")
        tryVerify(() => asked(list.model).order === "recordings")
        const composer = open(person("composer"))
        compare(findChild(composer.page, "discoverySort").options.map(option => option.value), ["name", "catalogue", "recordings"])
        compare(findChild(composer.page, "discoveryGroup").options.map(option => option.value), ["", "album", "form"])
    }
    function test_a_grouping_is_asked_for_kept_and_drawn() {
        const list = open({mode: "compositions"})
        verify(asked(list.model).group === undefined)
        findChild(list.page, "discoveryGroup").picked("composer")
        tryVerify(() => asked(list.model).group === "composer")
        compare(SettingsModel.kept("ui.compositions.group"), "composer")
        list.model.document = JSON.stringify({total: 4, works: 2, items: [
            {kind: "group", group: "composer", name: "Johann Sebastian Bach", detail: "1685-1750", count: 1, album: 0},
            {kind: "work", name: "15 Inventions", work: "i", composers: ["Johann Sebastian Bach"], recordings: 1},
            {kind: "group", group: "composer", name: "", detail: "", count: 1, album: 0},
            {kind: "work", name: "Loose", work: "l", composers: [], recordings: 1}]})
        tryVerify(() => !list.page.waiting)
        const head = findChild(list.page, "discoveryGroup:Johann Sebastian Bach")
        verify(head)
        compare(findChild(head, "discoveryWorkDetails").text, "1685-1750 · 1 composition")
        const unnamed = findChild(list.page, "discoveryGroup:")
        compare(findChild(unnamed, "discoveryWorkTitle").text, "Composer not tagged")
        compare(unnamed.enabled, false)
        mouseClick(head, head.width / 2, head.height / 2, Qt.RightButton)
        compare(findChild(list.page, "workContextMenu").visible, false)
        mouseClick(head, 80, head.height / 2)
        compare(Navigation.went, ["composers", JSON.stringify({kind: "composer", name: "Johann Sebastian Bach", work: "", composers: []})])
        const next = open({mode: "compositions", visit: "9"})
        compare(asked(next.model).group, "composer")
    }
    function test_each_grouping_has_its_own_order_until_one_is_chosen() {
        const list = open({mode: "compositions"})
        const sort = findChild(list.page, "discoverySort"), group = findChild(list.page, "discoveryGroup")
        const label = () => sort.options[sort.current].text
        compare([asked(list.model).order, label()], ["name", "Name"])
        for (const [under, order, text] of [["album", "album", "Album order"], ["composer", "catalogue", "Catalog number"], ["form", "catalogue", "Catalog number"], ["", "name", "Name"]]) {
            group.picked(under)
            tryVerify(() => asked(list.model).order === order && asked(list.model).group === (under || undefined))
            compare(label(), text)
        }
        group.picked("album")
        compare(sort.options.map(option => option.value), ["album", "name", "composer", "catalogue", "recordings"])
        sort.picked("name")
        tryVerify(() => asked(list.model).order === "name" && asked(list.model).group === "album")
        compare(label(), "Name")
        sort.picked("album")
        tryVerify(() => asked(list.model).order === "album")
        // The order of an album means nothing without albums.
        group.picked("")
        tryVerify(() => asked(list.model).order === "name")
        const composer = open(person("composer"))
        compare(asked(composer.model).order, "catalogue")
        compare(asked(open(person("conductor")).model).order, "name")
    }
    function test_a_work_under_an_album_opens_and_plays_that_recording() {
        const list = open({mode: "compositions"})
        const key = JSON.stringify(["library", 7, ""])
        list.model.document = JSON.stringify({total: 3, works: 1, items: [{kind: "group", group: "form", name: "Suite", detail: "", count: 2, album: 0},
            {kind: "work", name: "Suite", work: "s", composers: ["Someone"], recordings: 3, album: 7, recording: key, recordingTitle: "Dances"},
            {kind: "work", name: "Loose", work: "l", composers: ["Someone"], recordings: 1, album: 7, recording: null}]})
        tryVerify(() => !list.page.waiting)
        waitForRendering(list.page)
        compare(findChild(list.page, "discoveryGroup:Suite").enabled, false)
        const menu = findChild(list.page, "workContextMenu"), row = findChild(list.page, "discoveryEntry:Suite")
        const chosen = {kind: "work", name: "Suite", work: "s", composers: ["Someone"], recording: key, recordingTitle: "Dances", album: 7}
        menu.show(row.modelData, false, {}, 0, 0)
        compare(JSON.parse(menu.selectionKey), chosen)
        menu.show(findChild(list.page, "discoveryEntry:Loose").modelData, false, {}, 0, 0)
        compare(JSON.parse(menu.selectionKey), {kind: "work", name: "Loose", work: "l", composers: ["Someone"]})
        menu.close()
        list.page.open(row.modelData)
        compare(Navigation.went[0], "compositions")
        compare(JSON.parse(Navigation.went[1]), chosen)
    }
    function test_an_album_heading_opens_the_album() {
        const list = open({mode: "compositions"})
        list.model.document = JSON.stringify({total: 1, works: 1, items: [{kind: "group", group: "album", name: "Dances", detail: "Player", count: 3, album: -12}]})
        tryVerify(() => !list.page.waiting)
        waitForRendering(list.page)
        const head = findChild(list.page, "discoveryGroup:Dances")
        mouseClick(head, 80, head.height / 2)
        compare([Navigation.page, Navigation.selectedId], ["album", -12])
    }
    readonly property var offered: ({
        sources: [{key: "local:default", label: "Local"}, {key: "server:x", label: "Attic"}],
        periods: [{value: "baroque", label: "Baroque", count: 3}, {value: "romantic", label: "Romantic", count: 2}],
        forms: [{value: "suite", label: "Suite", count: 1}, {value: "sonata", label: "Sonata", count: 4}]})
    function test_works_are_narrowed_by_source_period_and_form() {
        const list = open({mode: "compositions"})
        const button = findChild(list.page, "workFilters")
        verify(button.visible)
        list.model.document = JSON.stringify({items: [{kind: "work", name: "Suite", work: "s", composers: ["Someone"], recordings: 1,
            sources: [{label: "Local", icon: "", local: true}, {label: "Attic", icon: "", local: false}]}], total: 1, works: 1, filters: offered})
        tryVerify(() => !list.page.queryPending)
        compare(button.narrowed, false)
        button.clicked()
        const panel = findChild(list.page, "workFiltersPanel")
        tryVerify(() => panel.opened)
        const chip = value => findChild(panel.contentItem, "workFilter:" + value)
        compare(chip("baroque").text, "Baroque · 3")
        verify(chip("local:default").active && !chip("baroque").active)
        chip("baroque").clicked()
        tryVerify(() => (asked(list.model).periods || []).join() === "baroque")
        // The choices stay on screen while the answer is on its way.
        list.model.document = "{}"
        verify(chip("romantic"))
        chip("suite").clicked()
        chip("local:default").clicked()
        tryVerify(() => (asked(list.model).excluded_sources || []).join() === "local:default")
        compare([asked(list.model).periods, asked(list.model).forms], [["baroque"], ["suite"]])
        verify(button.narrowed)
        // A work opens on the same sources.
        list.page.open({kind: "work", name: "Suite", work: "s", composers: ["Someone"]})
        compare(JSON.parse(Navigation.went[1]).excluded_sources, ["local:default"])
        list.page.destroy(); wait(1)
        const again = open({mode: "compositions"})
        compare([asked(again.model).periods, asked(again.model).forms, asked(again.model).excluded_sources], [["baroque"], ["suite"], ["local:default"]])
        findChild(findChild(again.page, "workFiltersPanel").contentItem, "workFiltersReset").clicked()
        tryVerify(() => asked(again.model).excluded_sources.length === 0 && asked(again.model).periods.length === 0)
    }
    function test_nothing_left_by_the_filters_says_so() {
        const list = open({mode: "compositions"})
        const button = findChild(list.page, "workFilters")
        button.chosen(["medieval"], [])
        tryVerify(() => (asked(list.model).periods || []).length === 1)
        list.model.document = JSON.stringify({items: [], total: 0, works: 0, filters: offered})
        tryVerify(() => !list.page.queryPending)
        compare(findChild(list.page, "workFilters").narrowed, true)
    }
    function test_a_work_shows_each_source_that_has_it() {
        const list = open({mode: "compositions"})
        const sources = Array.from({length: 6}, (_, at) => ({label: "Source " + at, icon: "", local: at === 0}))
        list.model.document = JSON.stringify({total: 2, works: 2, items: [
            {kind: "work", name: "Two", work: "t", composers: ["Someone"], recordings: 1, sources: sources.slice(0, 2)},
            {kind: "work", name: "Six", work: "x", composers: ["Someone"], recordings: 1, sources: sources}]})
        tryVerify(() => !list.page.waiting)
        waitForRendering(list.page)
        const icons = name => {
            const found = [], walk = item => { if (item.objectName === "discoveryWorkSource") found.push(item.sourceInfo.label); for (const child of item.children) walk(child) }
            walk(findChild(list.page, "discoveryEntry:" + name)); return found
        }
        compare(icons("Two"), ["Source 0", "Source 1"])
        compare(icons("Six"), ["Source 0", "Source 1", "Source 2"])
    }
    function test_rows_are_asked_for_before_they_come_in() {
        const list = open({mode: "compositions"})
        list.model.document = JSON.stringify({total: 400, works: 400, items: [{kind: "work", name: "A", work: "a", composers: [], recordings: 1}]})
        tryVerify(() => !list.page.waiting)
        const view = findChild(list.page, "discoveryEntries")
        view.contentY = 100 * 56
        const screen = Math.ceil(view.height / 56)
        tryVerify(() => { const last = list.model.seeks[list.model.seeks.length - 1]; return last && last.first <= 100 - screen + 1 && last.last >= 100 + 2 * screen - 1 })
    }

    function test_rows_not_read_yet_are_a_skeleton() {
        const shown = open({mode: "compositions"})
        shown.model.document = JSON.stringify({total: 40, works: 40, items: [{kind: "work", name: "Suite", work: "s", composers: ["Someone"], recordings: 1}]})
        const rows = findChild(shown.page, "discoveryEntries")
        tryVerify(() => rows && rows.itemAtIndex(2) !== null)
        const read = rows.itemAtIndex(0), waiting = rows.itemAtIndex(2)
        verify(read.contentItem.visible && findChild(read, "discoveryWorkWaiting") === null)
        verify(!waiting.contentItem.visible, "no name, composer or count made up for it")
        const place = findChild(waiting, "discoveryWorkWaiting")
        verify(place && place.visible && place.width === waiting.width)
        compare(waiting.enabled, false)
    }
}
