import QtQuick
import QtTest
import app.chilpa
import "../../qml/Screens"

// Performers: the sections, what each one opens, and the second line of a
// person.
TestCase {
    id: test
    name: "Performers"
    when: windowShown
    visible: true
    width: 1100
    height: 700

    Component { id: pageOf; PerformersScreen { width: 1100; height: 700 } }

    function person(kind, name, recordings) { return { kind: kind, name: name, recordings: recordings, portrait: "" } }
    function section(id, name, list, key, people, total, over) { return { id: id, name: name, list: list, key: key, over: over || "", total: total || people.length, people: people } }
    function init() { failOnWarning(/ReferenceError|TypeError|Binding loop/); Navigation.went = []; Navigation.page = "" }

    function test_explore_opens_the_list_of_the_section_and_a_person_their_page() {
        const page = createTemporaryObject(pageOf, test)
        compare(page.pageModel.asked, ["performers:"])
        page.pageModel.answer({ sections: [
            section("conductors", "Conductors", "conductors", "", [person("conductor", "Ann", 3), person("conductor", "Bea", 1)], 30),
            section("orchestra", "Orchestras", "ensembles", "{\"role\":\"orchestra\"}", [person("ensemble", "Town Orchestra", 2)], 14)] })
        const conductors = findChild(page, "section:conductors"), orchestras = findChild(page, "section:orchestra")
        verify(conductors.y < orchestras.y)
        compare(findChild(conductors, "performer:Ann").detail, "3 recordings")
        compare(findChild(conductors, "performer:Bea").detail, "1 recording")
        const portrait = findChild(conductors, "periodPortrait")
        compare(portrait.radius, portrait.width / 2)
        findChild(conductors, "performersHeading").linkClicked()
        compare([Navigation.page, Navigation.selectedId], ["conductors", 0])
        findChild(orchestras, "performersHeading").linkClicked()
        compare(Navigation.went, ["ensembles", "{\"role\":\"orchestra\"}"])
        mouseClick(findChild(orchestras, "performer:Town Orchestra"))
        compare(Navigation.went, ["ensembles", JSON.stringify({ kind: "ensemble", name: "Town Orchestra" })])
    }

    // The list has more than the people: a search, an order, and those of the works that are not classical.
    function test_a_section_that_shows_everyone_still_opens_its_list() {
        const page = createTemporaryObject(pageOf, test)
        page.pageModel.answer({ sections: [section("choir", "Choirs", "ensembles", "{\"role\":\"choir\"}", [person("ensemble", "Bach Choir", 1)])] })
        compare(findChild(page, "performersHeading").link, "Explore")
        findChild(page, "performersHeading").linkClicked()
        compare(Navigation.went, ["ensembles", "{\"role\":\"choir\"}"])
    }

    function test_a_section_with_nobody_classical_opens_everyone() {
        const page = createTemporaryObject(pageOf, test)
        page.pageModel.answer({ sections: [section("conductors", "Conductors", "conductors", "{\"all\":true}", [], 3)] })
        verify(!page.empty)
        const slot = findChild(page, "section:conductors")
        verify(slot.height > 0)
        findChild(slot, "performersHeading").linkClicked()
        compare(Navigation.went, ["conductors", "{\"all\":true}"])
    }

    function test_an_instrument_says_that_its_people_are_soloists() {
        const page = createTemporaryObject(pageOf, test)
        page.pageModel.answer({ sections: [section("conductors", "Conductors", "conductors", "", [person("conductor", "Ann", 1)])] })
        const flat = findChild(page, "section:conductors").height
        page.pageModel.answer({ sections: [
            section("other", "Soloists", "soloists", "{\"role\":\"other\"}", [person("soloist", "Ann", 1)]),
            section("cello", "Cello", "soloists", "{\"role\":\"cello\"}", [person("soloist", "Bea", 1)], 1, "Soloists")] })
        compare(findChild(findChild(page, "section:cello"), "performersOver").text, "Soloists")
        compare(findChild(findChild(page, "section:other"), "performersOver").text, "")
        verify(findChild(page, "section:cello").height > flat)
        mouseClick(findChild(page, "performer:Bea"))
        compare(Navigation.went, ["soloists", JSON.stringify({ kind: "soloist", name: "Bea" })])
    }

    function test_nobody_says_why() {
        const page = createTemporaryObject(pageOf, test)
        page.pageModel.answer({ sections: [] })
        compare(findChild(page, "repertoireMessageTitle").text, "No performers of classical works yet")
    }
}
