import QtQuick
import QtTest
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../../qml/Screens"

TestCase {
    id: test
    name: "ConductorsEnsembles"
    when: windowShown
    visible: true
    width: 1100
    height: 780

    Component { id: screenMaker; DiscoveryScreen { width: 1100; height: 780 } }

    function init() {
        failOnWarning(/ReferenceError|TypeError|Binding loop|invalid context/)
        Visit.kept = ({})
        Navigation.went = []
        Navigation.page = ""
        Navigation.selectedId = 0
    }

    function test_a_list_shows_the_classical_ones_and_all_of_them_when_asked_data() {
        return [{tag: "conductors", title: "Conductors"}, {tag: "ensembles", title: "Orchestras & Ensembles"}]
    }
    function test_a_list_shows_the_classical_ones_and_all_of_them_when_asked(data) {
        const page = createTemporaryObject(screenMaker, this, {mode: data.tag})
        const model = findChild(page, "discoveryModel")
        const options = () => JSON.parse(model.requests[model.requests.length - 1].options)
        tryVerify(() => model.requests.length > 0)
        compare(options().classical, true, "the people of the page of performers")
        compare(findChild(page, "discoveryTools").title, data.title)
        verify(findChild(page, "discoverySearch").visible && findChild(page, "discoverySort").visible)
        const choice = findChild(page, "discoveryClassical")
        compare(choice.options.map(option => option.text), ["Classical", "All"])
        choice.activated(1)
        tryVerify(() => options().classical === undefined)
    }
    function test_a_list_opened_on_everyone_starts_with_all() {
        const page = createTemporaryObject(screenMaker, this, {mode: "conductors", routeKey: "{\"all\":true}"})
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        compare(JSON.parse(model.requests[0].options).classical, undefined)
        verify(findChild(page, "discoveryClassical").visible)
    }
    function test_a_part_of_a_list_is_named_by_its_answer() {
        const key = JSON.stringify({role: "choir"})
        const page = createTemporaryObject(screenMaker, this, {mode: "ensembles", routeKey: key})
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        compare([model.requests[0].kind, model.requests[0].key], ["ensembles", key])
        model.document = JSON.stringify({total: 1, title: "Choirs", items: [{kind: "ensemble", name: "Bach Choir", works: 1, recordings: 1, albums: 1, roles: ["choir"], portrait: ""}]})
        tryCompare(findChild(page, "discoveryTools"), "title", "Choirs")
    }
    function test_soloists_have_a_list_and_a_page_like_the_conductors() {
        const page = createTemporaryObject(screenMaker, this, {mode: "soloists"})
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        compare(model.requests[0].kind, "soloists")
        compare(findChild(page, "discoveryTools").title, "Soloists")
        verify(!findChild(page, "discoveryClassical").visible, "they are always the classical ones")
        model.document = JSON.stringify({total: 1, title: "Soloists", items: [{kind: "soloist", name: "Ann", works: 4, recordings: 5, albums: 3, roles: ["soloist"], portrait: ""}]})
        const content = findChild(page, "discoveryContent")
        tryCompare(content, "visible", true)
        const card = findChild(content.item, "discoveryEntry:Ann")
        compare(card.detail, "4 works · 3 albums")
        verify(card.personCard)
        mouseClick(card)
        const key = JSON.stringify({kind: "soloist", name: "Ann"})
        compare(Navigation.went, ["soloists", key])
        const detail = createTemporaryObject(screenMaker, this, {mode: "soloists", routeKey: key})
        const asked = findChild(detail, "discoveryModel")
        tryVerify(() => asked.requests.length > 0)
        compare(asked.requests[0].kind, "compositions")
        compare(findChild(detail, "discoveryTabs").options.map(option => option.text), ["Compositions", "Recordings", "Albums"])
        detail.changeTab(1)
        tryVerify(() => asked.requests.some(request => request.kind === "recordings"))
    }

    function test_conductors_root_and_detail_tabs() {
        const page = createTemporaryObject(screenMaker, this, {mode: "conductors"})
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        compare(model.requests[0].kind, "conductors")
        model.document = JSON.stringify({
            total: 1,
            items: [{kind: "conductor", name: "Sir Georg Solti", works: 4, recordings: 5, albums: 3, roles: ["conductor"], portrait: ""}]
        })
        const content = findChild(page, "discoveryContent")
        tryCompare(content, "visible", true)
        const card = findChild(content.item, "discoveryEntry:Sir Georg Solti")
        verify(card)
        mouseClick(card)
        compare(Navigation.went, ["conductors", JSON.stringify({kind: "conductor", name: "Sir Georg Solti"})])

        const detail = createTemporaryObject(screenMaker, this, {
            mode: "conductors",
            routeKey: JSON.stringify({kind: "conductor", name: "Sir Georg Solti"})
        })
        const detailModel = findChild(detail, "discoveryModel")
        tryVerify(() => detailModel.requests.length > 0)
        compare(detailModel.requests[0].kind, "compositions")
        const tabs = findChild(detail, "discoveryTabs")
        verify(tabs.visible)
        compare(tabs.options.map(option => option.text), ["Compositions", "Recordings", "Albums"])

        detailModel.document = JSON.stringify({
            total: 1,
            items: [{kind: "work", name: "The Marriage of Figaro", work: "figaro", composers: ["Wolfgang Amadeus Mozart"], album: 5, recordings: 1, tracks: 28, duration: 9900000, sources: ["Local"]}]
        })
        const detailContent = findChild(detail, "discoveryContent")
        tryCompare(detailContent, "visible", true)
        const workRow = findChild(detailContent.item, "discoveryEntry:The Marriage of Figaro")
        verify(workRow)
        mouseClick(workRow, workRow.width / 2, workRow.height / 2, Qt.RightButton)
        const menu = findChild(detailContent.item, "workContextMenu")
        tryCompare(menu, "visible", true)
        menu.actionChosen({act: "next"})
        compare(detailModel.queued.length, 1)
        compare(detailModel.queued[0].action, "next")

        detail.changeTab(1)
        tryVerify(() => detailModel.requests.some(request => request.kind === "recordings"))
    }

    function test_ensembles_display_choir_role_and_navigate_to_detail() {
        const page = createTemporaryObject(screenMaker, this, {mode: "ensembles"})
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        compare(model.requests[0].kind, "ensembles")
        model.document = JSON.stringify({
            total: 1,
            items: [{kind: "ensemble", name: "London Opera Chorus", works: 2, recordings: 2, albums: 1, roles: ["choir"], portrait: ""}]
        })
        const content = findChild(page, "discoveryContent")
        tryCompare(content, "visible", true)
        const card = findChild(content.item, "discoveryEntry:London Opera Chorus")
        verify(card)
        verify(card.detail.indexOf("Choir") >= 0)
        mouseClick(card)
        compare(Navigation.went, ["ensembles", JSON.stringify({kind: "ensemble", name: "London Opera Chorus"})])
    }
}
