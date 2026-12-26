import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.details
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Patterns"
import "../../qml/Components"

TestCase {
    id: suite
    name: "DetailsPanel"
    when: windowShown
    visible: true
    width: 300
    height: 600

    Component { id: factory; DetailsPanel { width: 300; height: 600 } }

    function person(name, roles, target) { return { name: name, roles: roles, target: target, key: target ? name : "", portrait: "" } }
    readonly property var sites: ["MusicBrainz", "Discogs", "Last.fm"].map(name => ({ name: name, url: "https://example.org/" + name }))

    function init() {
        DetailsRecords.sites = []
        DetailsRecords.records = {
            5: { id: 5, title: "Looked at", people: [person("Ann Reed", "Conductor, Soloist", "conductors"), person("The Hall Players", "", "")],
                label: { name: "Own Label", target: "labels", key: "own" }, sites: sites },
            42: { id: 42, title: "Playing", people: [person("Someone", "", "artist")], label: null, sites: [] },
            7: { id: 7, title: "", people: [], label: null, sites: [] }
        }
        Navigation.screen = "home"; Navigation.routeId = 0; Navigation.routeKey = ""; Navigation.went = []
        Details.shown = 0
    }
    function made(playing) {
        const panel = createTemporaryObject(factory, suite, { playing: playing || 0 })
        verify(panel)
        waitForRendering(panel)
        return panel
    }
    function rows(panel) { const list = findChild(panel, "detailsList"); list.forceLayout(); return list }

    function test_the_record_of_the_page_goes_before_the_one_that_plays() {
        const panel = made(42)
        compare(panel.about.title, "Playing", "outside a record")
        Navigation.screen = "album"; Navigation.routeId = 5
        compare(panel.about.title, "Looked at")
        Details.shown = 42
        compare(panel.about.title, "Playing", "the edition the page shows, not the one it was asked for")
        Navigation.screen = "artists"; Details.shown = 5
        compare(panel.about.title, "Playing", "another page left its record behind")
    }

    // A blocked record opens by its source's address and not by its card.
    function test_a_record_opened_by_its_address_is_the_one_looked_at() {
        const card = Sources.referenceCard("fixture", "album:4")
        const known = Object.assign({}, DetailsRecords.records)
        known[card] = { id: card, title: "By address", people: [], label: null, sites: [] }
        DetailsRecords.records = known
        const panel = made(42)
        Navigation.screen = "source"; Navigation.routeKey = "fixture native:album:4"
        compare(panel.about.title, "By address")
        for (const other of ["fixture native:artist:4", "fixture native:album:4|items", "fixture"]) {
            Navigation.routeKey = other
            compare(panel.about.title, "Playing", other)
        }
    }

    function test_each_name_opens_its_page_and_one_without_a_page_is_text() {
        const panel = made(5), list = rows(panel)
        compare(list.count, 2)
        const first = list.itemAtIndex(0), second = list.itemAtIndex(1)
        compare(findChild(first, "personName").text, "Ann Reed")
        compare(findChild(first, "personRoles").text, "Conductor, Soloist")
        verify(!findChild(second, "personRoles").visible)
        mouseClick(first)
        compare(Navigation.went, ["conductors", "Ann Reed"])
        Navigation.went = []
        mouseClick(second)
        compare(Navigation.went, [], "nobody there to open")
        verify(!second.enabled)
    }

    function test_the_label_and_the_sites_answer_to_a_click() {
        const panel = made(5)
        rows(panel)
        mouseClick(findChild(panel, "detailsLabel"))
        compare(Navigation.went, ["labels", "own"])
        const site = findChild(panel, "detailsSite")
        compare(DetailsRecords.sites, [], "drawing them asks for nothing")
        mouseClick(site)
        compare(DetailsRecords.sites, ["MusicBrainz"])
    }

    function test_each_site_is_a_button_with_its_name() {
        const panel = made(5)
        rows(panel)
        const found = findChild(panel, "detailsSite").parent.children.filter(item => item.objectName === "detailsSite")
        compare(found.map(site => site.Accessible.name), ["MusicBrainz", "Discogs", "Last.fm"])
        for (const site of found) compare(site.Accessible.role, Accessible.Button)
    }

    function test_portraits_and_the_logo_start_where_the_titles_do() {
        const panel = made(5), list = rows(panel)
        const left = item => item.mapToItem(panel, 0, 0).x
        const row = list.itemAtIndex(0)
        compare(left(findChild(row, "personPortrait")), Metrics.gap12)
        compare(left(findChild(panel, "detailsLabelLogo")), Metrics.gap12)
        verify(left(row.background) >= Metrics.gap4 && left(row.background) + row.background.width <= panel.width - Metrics.gap4)
    }

    function test_what_a_record_does_not_have_is_not_drawn() {
        const panel = made(42)
        rows(panel)
        verify(!findChild(panel, "detailsLabel").visible)
        compare(findChild(panel, "detailsSite"), null)
        verify(!findChild(panel, "detailsEmpty").visible)
    }

    function test_nothing_at_all_is_said_once() {
        for (const playing of [7, 0]) {
            const panel = made(playing)
            verify(findChild(panel, "detailsEmpty").visible)
            verify(!findChild(panel, "detailsList").visible)
        }
    }

    function test_many_people_scroll_and_only_those_in_view_exist() {
        const records = DetailsRecords.records
        records[9] = { id: 9, title: "Many", people: Array.from({ length: 400 }, (_, i) => person("Person " + i, "Soloist", "artist")), label: null, sites: sites }
        DetailsRecords.records = records
        const panel = made(9), list = rows(panel)
        verify(list.contentHeight > list.height)
        const alive = list.contentItem.children.filter(item => item.objectName === "detailsPerson").length
        verify(alive > 0 && alive < 60, alive + " rows for 400 people")
        list.positionViewAtEnd()
        list.forceLayout()
        verify(findChild(panel, "detailsSite"), "the addresses follow the last one")
    }

    // The answer comes after the panel, and the heading over the first name
    // gets its height then.
    function test_every_record_starts_at_its_heading() {
        const many = id => ({ id: id, title: "Many " + id, people: Array.from({ length: 40 }, (_, i) => person("Person " + i, "Soloist", "artist")), label: null, sites: sites })
        DetailsRecords.records = { 9: many(9), 10: many(10) }
        const panel = made(0), list = findChild(panel, "detailsList")
        const top = () => list.headerItem.mapToItem(list, 0, 0).y
        for (const id of [9, 10]) {
            panel.playing = id
            tryVerify(() => list.count === 40 && list.headerItem.height > 0)
            tryVerify(() => top() === 0, 1000, "record " + id + " starts at " + top())
            list.positionViewAtEnd()
            verify(top() < 0)
        }
    }

    function test_long_names_and_roles_stay_inside() {
        DetailsRecords.records = { 3: { id: 3, title: "A title far longer than the head of a panel can hold", label: { name: "Eine außerordentlich lange Schallplattengesellschaft", target: "labels", key: "x" }, sites: sites,
            people: [person("Donaudampfschifffahrtsgesellschaftskapellmeister Beispielname", "Conductor, Choir Conductor, Soloist, Chamber Orchestra, Ensemble", "artist"), person("After", "", "artist")] } }
        const panel = made(3)
        panel.width = 212
        waitForRendering(panel)
        const list = rows(panel), first = list.itemAtIndex(0), second = list.itemAtIndex(1)
        for (const name of ["personName", "personRoles"]) {
            const text = findChild(first, name)
            verify(text.contentWidth <= text.width + 1, name)
            const end = text.mapToItem(first, 0, text.height).y
            verify(end <= first.height, name + " ends inside its row")
        }
        verify(second.y >= first.y + first.height)
    }

    function test_closing_is_asked_not_done() {
        const panel = made(5)
        let closed = 0
        panel.closed.connect(() => ++closed)
        mouseClick(findChild(panel, "detailsClose"))
        compare(closed, 1)
    }
}
