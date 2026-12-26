import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.discovery
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../../qml/Screens"
import "../../qml/Patterns"
import "../../qml/Components"

TestCase {
    name: "LabelsAndSidebarViews"
    when: windowShown
    width: 1080
    height: 700
    visible: true

    Component { id: screenMaker; DiscoveryScreen { anchors.fill: parent } }
    Component { id: routeMaker; DiscoveryRouteState {} }
    Component { id: artistSidebarMaker; ArtistSidebarView { width: 960; height: 560 } }

    Component { id: entryMaker; DiscoveryEntry { width: Metrics.discoveryEntryWidth } }
    Component { id: rowMaker; EntitySidebarRow { width: Metrics.scenePanelRailWidth } }
    Component { id: browserMaker; EntitySidebarBrowser { width: 960; height: 560; entityKind: "label" } }
    Component {
        id: artistModelMaker
        QtObject {
            property var names: []
            property bool ready: true
            property string error: ""
            property int rev: 1
            property string groupIndex: "[]"
            readonly property int albums: names.length
            function artist(index, revision) { return JSON.stringify({ title: names[index] || "", sources: [] }) }
            function title(index, revision) { return names[index] || "" }
            function subtitle(index, revision) { return "7 records" }
        }
    }

    // A list read by pages: only the rows of `read` have arrived.
    function paged(count, read) {
        return { names: Array.from({ length: count }, (_, row) => "Label " + String(row).padStart(3, "0")), read: read }
    }
    function browse(list, properties) {
        return createTemporaryObject(browserMaker, this, Object.assign({
            total: list.names.length, query: "first",
            entryAt: (index, revision) => list.read(index) ? { name: list.names[index], raw: { kind: "label", name: list.names[index] } } : ({})
        }, properties || {}))
    }
    function labelsDocument(count, missing) {
        const items = []
        for (let row = 0; row < count; ++row) items.push(row >= missing ? null : { kind: "label", name: "Label " + row, albums: 1 })
        return JSON.stringify({ total: count, letters: [[0, "L"]], items: items })
    }

    function init() {
        Visit.kept = ({})
        Navigation.page = ""
        Navigation.went = []
        Library.excludedSources = []
        Sources.asked = []
        Sources.show({ albumLibraries: [], trackLibraries: [] })
        SettingsModel.keep("ui.labels.view", "grid")
        SettingsModel.keep("ui.composers.view", "grid")
        SettingsModel.keep("ui.artists.view", "grid")
    }

    function test_a_label_shows_its_logo_and_its_glyph_while_there_is_none() {
        for (const [maker, properties] of [[entryMaker, { entry: { kind: "label", name: "Blue Note" } }], [rowMaker, { kind: "label", name: "Blue Note" }]]) {
            const item = createTemporaryObject(maker, this, properties)
            const found = findChild(findChild(item, "labelLogo"), "portraitResolver")
            verify(found)
            compare([found.label, found.name, found.active].join(), "true,Blue Note,true")
            tryVerify(() => findChild(item, "artFallback") !== null)
            found.source = Qt.resolvedUrl("../../../chilpa-qt-kit/assets/missing.png")
            compare(findChild(item, "artImage").source.toString() !== "", true)
            item.activeImages = false
            compare(found.active, false, "out of sight, nothing is looked for")
            compare(findChild(item, "artImage").source.toString(), "")
        }
    }
    function test_every_other_entry_keeps_its_glyph() {
        for (const [kind, glyph] of [["genre", Icons.hierarchy2], ["composer", Icons.pencil], ["conductor", Icons.user], ["recording", Icons.disc], ["work", Icons.music]])
            compare(findChild(createTemporaryObject(entryMaker, this, { entry: { kind: kind, name: "Name" } }), "entryGlyph").glyph, glyph, kind)
    }
    function test_only_labels_ask_for_a_logo() {
        verify(!findChild(createTemporaryObject(entryMaker, this, { entry: { kind: "genre", name: "Jazz" } }), "labelLogo"))
        verify(!findChild(createTemporaryObject(rowMaker, this, { kind: "composer", name: "Bach" }), "labelLogo"))
    }

    function test_a_route_that_changes_its_mode_opens_in_the_view_kept_for_it() {
        SettingsModel.keep("ui.labels.view", "sidebar")
        const route = createTemporaryObject(routeMaker, this, { mode: "genres" })
        for (const [mode, view] of [["labels", "sidebar"], ["composers", "grid"], ["labels", "sidebar"], ["genres", "grid"]]) {
            route.mode = mode
            compare(route.viewMode, view, mode)
        }
    }

    function test_labels_page_lists_labels_filters_sources_and_switches_to_sidebar() {
        const page = createTemporaryObject(screenMaker, this, { mode: "labels" })
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        compare(model.requests[model.requests.length - 1].kind, "labels")
        model.document = JSON.stringify({
            total: 2,
            sources: [
                { key: "local:default", label: "Local library", icon: "" },
                { key: "plugin:fixture", label: "Fixture source", icon: "" }
            ],
            excluded_sources: [],
            letters: [[0, "B"], [1, "E"]],
            items: [
                { kind: "label", name: "Blue Note", albums: 5 },
                { kind: "label", name: "ECM Records", albums: 3 }
            ]
        })
        tryVerify(() => findChild(page, "discoveryEntries") !== null)
        verify(!findChild(page, "genreSources").visible, "Labels does not use the separate GenreSources menu")
        const sourcesButton = findChild(page, "labelSources")
        verify(sourcesButton !== null && sourcesButton.visible, "Labels uses the shared SourcesPopover filter button")
        const popover = findChild(page, "labelSourcesPopover")
        verify(popover !== null && popover.sourcesOnly && !popover.showAlbumGrouping)
        Sources.show({
            albumLibraries: [{ id: "fixture", name: "Fixture Source", icon: "", enabled: false }],
            trackLibraries: [{ id: "fixture", name: "Fixture Source", icon: "", enabled: false }]
        })
        popover.open()
        tryVerify(() => findChild(popover.contentItem, "sourceSwitch-plugin:fixture") !== null)
        const pluginToggle = findChild(popover.contentItem, "sourceSwitch-plugin:fixture")
        compare(pluginToggle.checked, false, "an unintegrated plugin still appears in Labels SourcesPopover")
        pluginToggle.toggled(true)
        verify(Sources.asked.some(call => call[0] === "album_library" && call[1] === "fixture" && call[2] === "true"))
        popover.close()
        const switcher = findChild(page, "discoveryViewSwitcher")
        verify(switcher.visible, "Labels offers grid/sidebar view switcher")

        Library.excludedSources = ["local:default"]
        tryVerify(() => {
            const last = model.requests[model.requests.length - 1]
            return last && last.kind === "labels" && JSON.parse(last.options).excluded_sources.indexOf("local:default") >= 0
        }, 2000, "Labels refreshes with Library.excludedSources")
        Library.excludedSources = []
        tryVerify(() => {
            const last = model.requests[model.requests.length - 1]
            return last && last.kind === "labels" && JSON.parse(last.options).excluded_sources.length === 0
        })

        switcher.modeChosen("sidebar")
        compare(SettingsModel.kept("ui.labels.view"), "sidebar")
        tryVerify(() => findChild(page, "entitySidebarList") !== null)
        tryCompare(findChild(page, "entitySidebarTitle"), "text", "Blue Note")
        const albumsModel = findChild(page, "entitySidebarAlbums")
        compare(JSON.parse(albumsModel.key), { kind: "label", name: "Blue Note", excluded_sources: [] })

        const secondRow = findChild(page, "entitySidebarRow:ECM Records")
        verify(secondRow !== null)
        secondRow.activated()
        tryCompare(findChild(page, "entitySidebarTitle"), "text", "ECM Records")
        compare(JSON.parse(albumsModel.key).name, "ECM Records")

        findChild(page, "entitySidebarOpenFull").clicked()
        compare(Navigation.went[0], "labels")
        compare(JSON.parse(Navigation.went[1]).name, "ECM Records")
    }

    function test_composers_screen_supports_optional_sidebar_view() {
        const page = createTemporaryObject(screenMaker, this, { mode: "composers" })
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        model.document = JSON.stringify({
            total: 2,
            letters: [[0, "B"], [1, "M"]],
            items: [
                { kind: "composer", name: "Johann Sebastian Bach", albums: 8 },
                { kind: "composer", name: "Wolfgang Amadeus Mozart", albums: 6 }
            ]
        })
        const switcher = findChild(page, "discoveryViewSwitcher")
        verify(switcher.visible)
        switcher.modeChosen("sidebar")
        compare(SettingsModel.kept("ui.composers.view"), "sidebar")
        tryVerify(() => findChild(page, "entitySidebarList") !== null)
        tryCompare(findChild(page, "entitySidebarTitle"), "text", "Johann Sebastian Bach")
        const albumsModel = findChild(page, "entitySidebarAlbums")
        compare(JSON.parse(albumsModel.key).kind, "composer")
    }

    function test_artist_sidebar_view_is_lazy_and_forwards_selection_and_role() {
        const fakeArtists = {
            ready: true,
            error: "",
            albums: 2,
            rev: 1,
            groupIndex: JSON.stringify([[0, "A"], [1, "D"]]),
            artist: index => JSON.stringify(index === 0
                ? { title: "Accept", portrait: "", sources: [{ local: true, key: "Accept" }] }
                : { title: "Dio", portrait: "", sources: [{ local: true, key: "Dio" }] }),
            title: index => index === 0 ? "Accept" : "Dio",
            subtitle: index => index === 0 ? "5 records" : "2 records"
        }
        let opened = null
        const view = createTemporaryObject(artistSidebarMaker, this, { artists: fakeArtists, role: "album", active: false })
        view.openArtist.connect(artist => { opened = artist })
        compare(view.item, null, "sidebar stays unloaded while in Grid mode")
        view.active = true
        tryVerify(() => findChild(view, "entitySidebarTitle") !== null)
        tryCompare(findChild(view, "entitySidebarTitle"), "text", "Accept")
        const albumsModel = findChild(view, "entitySidebarAlbums")
        compare(JSON.parse(albumsModel.key), { kind: "artist", name: "Accept", role: "album", excluded_sources: [] })
        findChild(view, "entitySidebarOpenFull").clicked()
        compare(opened.title, "Accept")
    }

    function test_a_refresh_keeps_a_selection_below_the_first_page() {
        let far = true
        const list = paged(200, index => index < 60 || far)
        const browser = browse(list)
        tryCompare(browser, "selectedName", "Label 000")
        browser.selectRow(150)
        compare(browser.selectedName, "Label 150")

        far = false
        browser.revision++
        wait(50)
        compare(browser.selectedName, "Label 150", "its page has not arrived again")
        list.names.unshift("Label !")
        browser.total = list.names.length
        browser.revision++
        wait(50)
        compare(browser.selectedName, "Label 150", "a row added above does not choose another")
        browser.ready = false
        browser.total = 0
        wait(50)
        compare(browser.selectedName, "Label 150", "an unanswered list is not an empty one")
    }

    function test_another_question_chooses_again_and_an_empty_answer_clears() {
        const list = paged(200, index => index < 60)
        const browser = browse(list)
        tryCompare(browser, "selectedName", "Label 000")
        browser.selectRow(3)
        browser.query = "reordered"
        browser.revision++
        wait(50)
        compare(browser.selectedName, "Label 003", "still among the rows, so still chosen")
        list.names = ["Zeta", "Yam"]
        browser.query = "z"
        browser.total = 2
        browser.revision++
        tryCompare(browser, "selectedName", "Zeta")
        browser.query = "nothing"
        browser.total = 0
        tryCompare(browser, "selectedName", "")
    }

    function test_a_chosen_name_that_is_gone_gives_way_to_the_first() {
        const list = paged(3, () => true)
        const browser = browse(list)
        tryCompare(browser, "selectedName", "Label 000")
        browser.selectRow(1)
        list.names = ["Label 000", "Label 002"]
        browser.total = 2
        browser.revision++
        tryCompare(browser, "selectedName", "Label 000")
    }

    function test_the_rows_in_view_are_the_ones_asked_for() {
        const asked = []
        const letters = []
        for (let row = 0; row < 200; row += 2) letters.push([row, String.fromCharCode(65 + row / 2 % 26)])
        const browser = browse(paged(200, () => true), { letters: letters, seekRange: (first, last) => asked.push([first, last]) })
        const list = findChild(browser, "entitySidebarList")
        tryVerify(() => asked.length > 0)
        browser.jumpTo(120)
        tryVerify(() => list.indexAt(0, list.contentY) === 120)
        wait(50)
        const last = asked[asked.length - 1]
        verify(last[0] <= 120 && last[0] >= 120 - 8, "asked from " + last[0])
        const end = list.indexAt(0, list.contentY + list.height - 1)
        verify(last[1] >= end && last[1] <= end + 8, "asked to " + last[1] + ", in view to " + end)
    }

    function test_the_keyboard_walks_the_list_and_chooses() {
        const browser = browse(paged(100, () => true))
        const list = findChild(browser, "entitySidebarList")
        tryCompare(browser, "selectedName", "Label 000")
        verify(list.activeFocusOnTab)
        list.forceActiveFocus()
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        compare(list.currentIndex, 2)
        compare(browser.selectedName, "Label 000", "walking does not choose")
        keyClick(Qt.Key_Return)
        compare(browser.selectedName, "Label 002")
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_Space)
        compare(browser.selectedName, "Label 099")
        verify(list.contentY > 0, "the row walked to is in view")
        browser.revision++
        wait(50)
        compare(list.currentIndex, 99)
        const row = list.itemAtIndex(99)
        compare(row.Accessible.name, "Label 099")
        verify(row.Accessible.selected && row.focused)
    }

    function test_back_returns_to_the_chosen_label_and_its_place() {
        SettingsModel.keep("ui.labels.view", "sidebar")
        const page = createTemporaryObject(screenMaker, this, { mode: "labels", visit: "7" })
        const model = findChild(page, "discoveryModel")
        tryVerify(() => model.requests.length > 0)
        model.document = labelsDocument(200, 200)
        tryVerify(() => findChild(page, "entitySidebarList") !== null)
        const browser = findChild(page, "entitySidebarList").parent.parent
        tryCompare(browser, "selectedName", "Label 0")
        browser.jumpTo(145)
        browser.selectRow(150)
        tryCompare(browser, "firstRow", 145)
        page.destroy()
        wait(50)

        const back = createTemporaryObject(screenMaker, this, { mode: "labels", visit: "7" })
        const again = findChild(back, "discoveryModel")
        tryVerify(() => again.requests.length > 0)
        again.document = labelsDocument(200, 60)
        tryVerify(() => findChild(back, "entitySidebarList") !== null)
        const list = findChild(back, "entitySidebarList")
        tryCompare(findChild(back, "entitySidebarTitle"), "text", "Label 150")
        tryVerify(() => list.indexAt(0, list.contentY) === 145)
        tryVerify(() => again.seeks.some(range => range.first <= 150 && range.last >= 150), 1000, "the rows of the place are asked for")

        const anew = createTemporaryObject(screenMaker, this, { mode: "labels", visit: "8" })
        const fresh = findChild(anew, "discoveryModel")
        tryVerify(() => fresh.requests.length > 0)
        fresh.document = labelsDocument(200, 60)
        tryVerify(() => findChild(anew, "entitySidebarTitle") !== null)
        tryCompare(findChild(anew, "entitySidebarTitle"), "text", "Label 0")
    }

    Component {
        id: windowMaker
        Item {
            property var heard: []
            property alias browser: inner
            width: 960; height: 560
            Keys.onPressed: event => { heard = heard.concat([[event.key, event.modifiers & ~Qt.KeypadModifier]]); event.accepted = true }
            EntitySidebarBrowser { id: inner; anchors.fill: parent; total: 100; query: "first"; entryAt: (index, revision) => ({ name: "Label " + index }) }
        }
    }
    function test_the_window_s_shortcuts_go_past_the_list() {
        const shell = createTemporaryObject(windowMaker, this)
        const list = findChild(shell, "entitySidebarList")
        tryCompare(shell.browser, "selectedName", "Label 0")
        list.forceActiveFocus()
        list.walk(5)
        for (const modifier of [Qt.ControlModifier, Qt.AltModifier, Qt.MetaModifier]) {
            for (const key of [Qt.Key_Up, Qt.Key_Down, Qt.Key_Home, Qt.Key_Return]) {
                shell.heard = []
                keyClick(key, modifier)
                verify(shell.heard.some(pressed => pressed[0] === key && pressed[1] === modifier), "the window hears " + key + " with " + modifier)
                compare(list.currentIndex, 5)
            }
        }
        compare(shell.browser.selectedName, "Label 0")
        shell.heard = []
        keyClick(Qt.Key_Down)
        compare(list.currentIndex, 6)
        compare(shell.heard.length, 0, "a bare arrow is the list's")
    }

    function test_the_arrows_go_on_from_a_clicked_row() {
        const browser = browse(paged(100, () => true))
        const list = findChild(browser, "entitySidebarList")
        tryCompare(browser, "selectedName", "Label 000")
        list.forceActiveFocus()
        waitForRendering(browser)
        mouseClick(list.itemAtIndex(4))
        compare(browser.selectedName, "Label 004")
        keyClick(Qt.Key_Down)
        compare(list.currentIndex, 5)
    }

    function test_an_artist_is_looked_for_among_every_row() {
        const names = Array.from({ length: 200 }, (_, row) => "Artist " + row)
        const artists = createTemporaryObject(artistModelMaker, this, { names: names })
        const view = createTemporaryObject(artistSidebarMaker, this, { artists: artists, active: true, query: "" })
        tryVerify(() => view.item !== null && view.item.selectedName === "Artist 0")
        view.item.selectRow(150)

        view.query = "Artist 150"
        artists.names = ["Artist 150"]
        artists.rev++
        tryCompare(view.item, "selectedRow", 0)
        compare(view.item.selectedName, "Artist 150")
        view.query = ""
        artists.names = names
        artists.rev++
        tryCompare(view.item, "selectedRow", 150)
        compare(view.item.selectedName, "Artist 150", "clearing the search keeps the artist")

        artists.names = names.filter(name => name !== "Artist 150")
        artists.rev++
        tryCompare(view.item, "selectedName", "Artist 0")
    }

    function test_only_a_label_s_row_counts_its_records() {
        const artists = createTemporaryObject(artistModelMaker, this, { names: ["Singer"] })
        const view = createTemporaryObject(artistSidebarMaker, this, { artists: artists, active: true })
        tryVerify(() => findChild(view, "entitySidebarRow:Singer") !== null)
        compare(findChild(view, "entitySidebarRow:Singer").detail, "")
        for (const [mode, kind, detail] of [["labels", "label", "5 albums"], ["composers", "composer", ""]]) {
            SettingsModel.keep("ui." + mode + ".view", "sidebar")
            const page = createTemporaryObject(screenMaker, this, { mode: mode })
            const model = findChild(page, "discoveryModel")
            tryVerify(() => model.requests.length > 0)
            model.document = JSON.stringify({ total: 1, letters: [], items: [{ kind: kind, name: "Entry", albums: 5 }] })
            tryVerify(() => findChild(page, "entitySidebarRow:Entry") !== null)
            compare(findChild(page, "entitySidebarRow:Entry").detail, detail)
        }
    }

    function test_back_returns_to_the_chosen_artist() {
        const names = Array.from({ length: 200 }, (_, row) => "Artist " + row)
        const artists = createTemporaryObject(artistModelMaker, this, { names: names })
        const first = createTemporaryObject(artistSidebarMaker, this, { artists: artists, active: true, memory: "artists-7", query: "all" })
        tryVerify(() => first.item !== null && first.item.selectedName === "Artist 0")
        first.item.selectRow(120)
        first.active = false
        first.active = true
        tryVerify(() => first.item !== null)
        tryCompare(first.item, "selectedName", "Artist 120")
        compare(JSON.parse(findChild(first, "entitySidebarAlbums").key).name, "Artist 120")
    }

    function test_a_label_s_page_reads_no_list_and_says_what_labels_are() {
        const detail = createTemporaryObject(screenMaker, this, { mode: "labels", routeKey: JSON.stringify({ kind: "label", name: "Blue Note" }) })
        wait(Motion.searchSettle + 100)
        compare(findChild(detail, "discoveryModel").requests.length, 0)
        const root = createTemporaryObject(screenMaker, this, { mode: "labels" })
        verify(shows(root, "The labels that released the albums in your library."))
        verify(!shows(detail, "The labels that released the albums in your library."))
    }
    function shows(item, text) {
        if (item.text === text && item.visible) return true
        for (const child of item.children || []) if (shows(child, text)) return true
        return false
    }
}
