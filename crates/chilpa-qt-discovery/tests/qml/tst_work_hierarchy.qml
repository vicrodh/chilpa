import QtQuick
import QtTest
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../../qml/Patterns"

TestCase {
    id: test
    name: "WorkHierarchy"
    when: windowShown
    visible: true
    width: 960
    height: 540

    property var opened: []
    property var queued: []

    Component {
        id: headerMaker
        TrackGroupHeader { width: 600; work: true }
    }

    Component {
        id: tableMaker
        DiscoveryWorkTable {
            width: 920; height: 420
            onActivated: entry => test.opened.push(entry)
            onQueueRequested: (key, action, label) => test.queued.push({key: key, action: action, label: label})
        }
    }

    function init() {
        failOnWarning(/ReferenceError|TypeError|Binding loop|invalid context/)
        opened = []
        queued = []
        Navigation.went = []
        Navigation.page = ""
        Navigation.selectedId = 0
    }

    function test_depth_zero_and_depth_one_work_headers_render_distinctly() {
        const root = createTemporaryObject(headerMaker, this, {
            depth: 0, label: "The Marriage of Figaro", composer: "Wolfgang Amadeus Mozart", composerTarget: "composer:Wolfgang Amadeus Mozart"
        })
        const section = createTemporaryObject(headerMaker, this, {
            depth: 1, label: "Act I", meta: "18:45", composer: "Wolfgang Amadeus Mozart"
        })
        verify(root.implicitHeight > section.implicitHeight)
        const rootTitle = findChild(root, "workHeaderTitle")
        const sectionTitle = findChild(section, "workHeaderTitle")
        const sectionMeta = findChild(section, "workSectionMeta")
        verify(sectionTitle.parent.x > rootTitle.parent.x)
        verify(sectionTitle.font.pointSize < rootTitle.font.pointSize)
        verify(sectionMeta.visible)
        compare(sectionMeta.text, "18:45")
        verify(root.composerLabel.visible)
        verify(!section.composerLabel.visible)
    }

    function test_recording_structured_credits_activate_matching_role_kinds() {
        const table = createTemporaryObject(tableMaker, this, {
            recordings: true,
            entries: [{
                kind: "recording", name: "Figaro (1982)", recording: "[\"library\",1,0]",
                artist: "Sir Georg Solti · London Philharmonic Orchestra · Kiri Te Kanawa",
                conductors: ["Sir Georg Solti"],
                ensembles: ["London Philharmonic Orchestra"],
                soloists: ["Kiri Te Kanawa"],
                album: 10, tracks: 28, duration: 10200000
            }]
        })
        const rows = findChild(table, "discoveryEntries")
        tryVerify(() => !!rows.itemAtIndex(0))
        const credit = findChild(rows.itemAtIndex(0), "discoveryWorkCell:credit")
        compare(credit.textFormat, Text.StyledText)
        credit.linkActivated("0")
        credit.linkActivated("1")
        credit.linkActivated("2")
        compare(opened.length, 3)
        compare(opened[0], {kind: "conductor", name: "Sir Georg Solti"})
        compare(opened[1], {kind: "ensemble", name: "London Philharmonic Orchestra"})
        compare(opened[2], {kind: "performer", name: "Kiri Te Kanawa"})
    }

    function test_context_menu_offers_queue_album_and_role_actions() {
        const table = createTemporaryObject(tableMaker, this, {
            recordings: false,
            entries: [{
                kind: "work", name: "Symphony No. 9", work: "[\"symphony no. 9\",[\"beethoven\"],null]",
                composers: ["Ludwig van Beethoven"], album: 77, recordings: 2, tracks: 4, duration: 4200000, sources: ["Local"]
            }]
        })
        const rows = findChild(table, "discoveryEntries")
        tryVerify(() => !!rows.itemAtIndex(0))
        const row = rows.itemAtIndex(0)
        mouseClick(row, row.width / 2, row.height / 2, Qt.RightButton)
        const menu = findChild(table, "workContextMenu")
        tryCompare(menu, "visible", true)
        const acts = menu.entries.map(item => item.act).filter(Boolean)
        verify(acts.indexOf("play") >= 0)
        verify(acts.indexOf("shuffle") >= 0)
        verify(acts.indexOf("next") >= 0)
        verify(acts.indexOf("queue") >= 0)
        verify(acts.indexOf("later") >= 0)
        verify(acts.indexOf("album") >= 0)
        verify(acts.indexOf("composer") >= 0)

        menu.actionChosen({act: "queue"})
        compare(queued.length, 1)
        compare(queued[0].action, "queue")
        compare(JSON.parse(queued[0].key).work, "[\"symphony no. 9\",[\"beethoven\"],null]")

        menu.actionChosen({act: "composer", name: "Ludwig van Beethoven"})
        compare(opened.length, 1)
        compare(opened[0], {kind: "composer", name: "Ludwig van Beethoven"})

        menu.actionChosen({act: "album", album: 77})
        compare(Navigation.page, "album")
        compare(Navigation.selectedId, 77)
    }
}
