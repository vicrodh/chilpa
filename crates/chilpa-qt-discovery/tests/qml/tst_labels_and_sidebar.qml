import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.discovery
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"
import "../../qml/Patterns"

TestCase {
    name: "LabelsAndSidebarViews"
    when: windowShown
    width: 1080
    height: 700
    visible: true

    Component { id: screenMaker; DiscoveryScreen { anchors.fill: parent } }
    Component { id: artistSidebarMaker; ArtistSidebarView { width: 960; height: 560 } }

    function init() {
        Navigation.page = ""
        Navigation.went = []
        Library.excludedSources = []
        Sources.asked = []
        Sources.show({ albumLibraries: [], trackLibraries: [] })
        SettingsModel.keep("ui.labels.view", "grid")
        SettingsModel.keep("ui.composers.view", "grid")
        SettingsModel.keep("ui.artists.view", "grid")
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
}
