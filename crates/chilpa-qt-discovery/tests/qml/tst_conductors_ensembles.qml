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

    function test_compositions_root_tabs_switch_between_compositions_conductors_and_ensembles() {
        const page = createTemporaryObject(screenMaker, this, {mode: "compositions"})
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        compare(model.requests[0].kind, "compositions")
        const tabs = findChild(page, "discoveryTabs")
        verify(tabs.visible)
        compare(tabs.options.map(option => option.text), ["Compositions", "Instruments", "Conductors", "Orchestras & Ensembles"])
        compare(tabs.current, 0)

        page.changeTab(2)
        tryVerify(() => model.requests.some(request => request.kind === "conductors"))
        compare(findChild(page, "discoveryTools").title, "Compositions")

        page.changeTab(3)
        tryVerify(() => model.requests.some(request => request.kind === "ensembles"))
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
