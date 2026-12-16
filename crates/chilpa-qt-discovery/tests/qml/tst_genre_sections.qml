import QtQuick
import QtTest
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// A genre's sections move and hide as the Home's do: one kept order for
// every genre, the hero and description fixed above them, the genre tags
// below, and nothing made or read for a section that is hidden.
TestCase {
    id: test
    name: "GenreSections"
    when: windowShown
    visible: true
    width: 1100; height: 600
    readonly property string preference: "ui.genre.sections"
    readonly property var defaultOrder: ["albums", "artists", "releases", "discovery", "subgenres"]
    Component { id: maker; DiscoveryScreen { width: 1100; height: 600 } }

    function init() {
        failOnWarning(/ReferenceError|TypeError|Binding loop|invalid context/)
        SettingsModel.keep(preference, "")
        // A page of the same route would otherwise reopen at the last test's scroll.
        Visit.kept = ({}); Navigation.went = []
    }
    function cleanup() { SettingsModel.keep(preference, "") }

    function open(kept) {
        if (kept !== undefined) SettingsModel.keep(preference, JSON.stringify(kept))
        const page = createTemporaryObject(maker, test, {routeKey: JSON.stringify({kind: "genre", name: "Rock"})})
        findChild(page, "discoveryModel").document = JSON.stringify({
            items: [1, 2, 3].map(n => ({kind: "genre", name: "Style " + n, images: [], albums: n})), total: 3,
            summary: {albums: 4, images: []}, description: "Loud guitars.", resolutions: [{original: "rock"}]})
        tryCompare(findChild(page, "discoveryContent"), "visible", true)
        return page
    }
    // What the plugins send once asked: something for both of their sections.
    function answer(page) {
        const releases = [1, 2].map(id => ({id: -id, name: "Release " + id, credit: "Performer", image: ""}))
        const artists = [1, 2].map(id => ({id: -10 - id, key: "one native:artist:" + id, name: "Artist " + id, image: ""}))
        findChild(page, "genrePluginModel").document = JSON.stringify({items: [], plugins: [{id: "one", name: "Source", newReleases: releases, artists: artists}]})
    }
    function order(page) {
        const keys = []
        for (const child of findChild(page, "genreOverviewBody").children)
            if (child.objectName.startsWith("genreSection:")) keys.push(child.objectName.slice("genreSection:".length))
        return keys
    }
    function tryOrder(page, expected) { tryVerify(() => JSON.stringify(order(page)) === JSON.stringify(expected), 1000, "order " + JSON.stringify(order(page))) }
    function customize(page) {
        const button = findChild(page, "genreCustomize")
        verify(button.visible, "the overview offers Customize in its title line")
        waitForRendering(button)
        mouseClick(button, button.width / 2, button.height / 2)
        const dialog = findChild(page, "genreCustomizer")
        tryVerify(() => dialog && dialog.opened)
        return dialog
    }
    function press(dialog, name) {
        let button
        tryVerify(() => { button = findChild(dialog.contentItem, name); return !!button })
        waitForRendering(button)
        mouseClick(button, button.width / 2, button.height / 2)
    }
    // Hero, description, the placed sections in their order, then the tags: top to bottom.
    function stacked(page) {
        const items = [findChild(page, "genreHero"), findChild(page, "genreDescription")]
            .concat(order(page).map(key => findChild(page, "genreSection:" + key)).filter(slot => slot.visible))
            .concat([findChild(page, "genreTags")])
        for (let i = 1; i < items.length; i++)
            if (items[i].y < items[i - 1].y + items[i - 1].height) return false
        return true
    }

    function test_the_sections_open_in_the_default_order_between_the_fixed_ones() {
        const page = open()
        compare(order(page), defaultOrder)
        const body = findChild(page, "genreOverviewBody")
        compare(body.children[0], findChild(page, "genreHero"))
        compare(body.children[1], findChild(page, "genreDescription"))
        compare(body.children[body.children.length - 1], findChild(page, "genreTags"))
        const view = findChild(page, "genreOverviewScroll")
        tryVerify(() => view.contentHeight > view.height)
        view.contentY = view.contentHeight - view.height
        tryVerify(() => findChild(page, "genrePluginModel").requests.length > 0)
        answer(page)
        tryVerify(() => findChild(page, "genreSection:releases").visible && findChild(page, "genreSection:discovery").visible)
        tryVerify(() => stacked(page), 1000, "every placed section sits between the description and the tags, in order")
    }

    function test_customize_lists_the_five_sections_with_no_count() {
        const page = open()
        const dialog = customize(page)
        compare(dialog.sections.map(section => section.id), defaultOrder)
        compare(dialog.sections.map(section => section.title), ["Albums in your library", "Artists in your library",
            "New releases from your plugins", "Artist discovery", "Subgenres"])
        let count
        tryVerify(() => { count = findChild(dialog.contentItem, "sectionCount_albums"); return !!count })
        verify(!count.visible, "a genre's section has no size to choose")
        verify(findChild(dialog.contentItem, "sectionMoveUp_albums"))
    }

    function test_a_moved_section_stays_moved_after_restore() {
        const page = open()
        const mounted = findChild(page, "genreSection:albums")
        const dialog = customize(page)
        press(dialog, "sectionMoveUp_subgenres")
        const moved = ["albums", "artists", "releases", "subgenres", "discovery"]
        tryOrder(page, moved)
        compare(JSON.parse(SettingsModel.kept(preference)).map(row => row.id), moved)
        compare(findChild(page, "genreSection:albums"), mounted, "a move keeps the other sections mounted")
        dialog.close()
        tryVerify(() => stacked(page))
        page.visible = false
        const reopened = open()
        compare(order(reopened), moved, "another genre opens in the kept order")
        verify(stacked(reopened))
    }
    function test_a_hidden_section_is_not_made_and_costs_no_read() {
        const page = open([{id: "albums", enabled: false}, {id: "releases", enabled: false}, {id: "discovery", enabled: false}])
        compare(order(page), ["artists", "subgenres"])
        compare(findChild(page, "genreSection:albums"), null)
        compare(findChild(page, "genreAlbumShelf"), null)
        compare(findChild(page, "genreSection:releases"), null)
        const view = findChild(page, "genreOverviewScroll")
        tryVerify(() => view.contentHeight > view.height)
        view.contentY = view.contentHeight - view.height
        const shelves = findChild(page, "genrePluginShelves")
        wait(50)
        compare(shelves.nearViewport, false, "no placed plugin section, nothing near")
        compare(findChild(page, "genrePluginModel").requests.length, 0, "hidden plugin sections never ask")
        verify(stacked(page))
    }

    function test_hiding_and_showing_a_section_from_customize_keeps_the_others_mounted() {
        const page = open()
        const artists = findChild(page, "genreSection:artists")
        const dialog = customize(page)
        press(dialog, "sectionToggle_albums")
        tryOrder(page, ["artists", "releases", "discovery", "subgenres"])
        compare(findChild(page, "genreSection:albums"), null)
        compare(findChild(page, "genreSection:artists"), artists)
        compare(JSON.parse(SettingsModel.kept(preference)).find(row => row.id === "albums").enabled, false)
        press(dialog, "sectionToggle_albums")
        tryOrder(page, defaultOrder)
        compare(findChild(page, "genreSection:artists"), artists)
        dialog.close()
    }

    function test_restore_defaults_brings_back_the_default_order() {
        const page = open([{id: "subgenres"}, {id: "albums", enabled: false}])
        compare(order(page), ["subgenres", "artists", "releases", "discovery"])
        const dialog = customize(page)
        dialog.restored()
        tryOrder(page, defaultOrder)
        compare(SettingsModel.kept(preference), "[]")
        dialog.close()
    }

    function test_the_fixed_sections_stay_put_whatever_the_order() {
        const page = open([{id: "subgenres"}, {id: "discovery"}, {id: "artists"}, {id: "releases"}, {id: "albums"}])
        compare(order(page), ["subgenres", "discovery", "artists", "releases", "albums"])
        const body = findChild(page, "genreOverviewBody")
        compare(body.children[0], findChild(page, "genreHero"))
        compare(body.children[1], findChild(page, "genreDescription"))
        compare(body.children[body.children.length - 1], findChild(page, "genreTags"))
        tryVerify(() => stacked(page))
        const tags = findChild(page, "genreTags")
        const albums = findChild(page, "genreSection:albums")
        verify(tags.y > albums.y, "the genre tags stay below the last section")
    }

    // The plugin read waits for a placed plugin section to come near the
    // viewport, wherever the listener put it.
    function test_plugin_sections_are_read_where_they_were_placed() {
        const below = open()
        const view = findChild(below, "genreOverviewScroll")
        const overview = findChild(below, "discoveryContent").item
        const releases = findChild(below, "genreSection:releases")
        verify(overview.startOf(releases) > view.height + Metrics.sceneCardHeight, "in the default order the plugins start below the fold")
        wait(50)
        compare(findChild(below, "genrePluginShelves").nearViewport, false)
        compare(findChild(below, "genrePluginModel").requests.length, 0)
        view.contentY = view.contentHeight - view.height
        tryCompare(findChild(below, "genrePluginShelves"), "nearViewport", true)
        below.visible = false

        const above = open([{id: "releases"}, {id: "albums"}, {id: "artists"}, {id: "discovery"}, {id: "subgenres"}])
        const placed = findChild(above, "genreSection:releases")
        compare(findChild(above, "genreOverviewScroll").contentY, 0)
        verify(!placed.visible, "nothing read yet: the section is empty and unplaced")
        tryCompare(findChild(above, "genrePluginShelves"), "nearViewport", true)
        tryVerify(() => findChild(above, "genrePluginModel").requests.length > 0, 1000, "a plugin section moved to the top asks without a scroll")
        compare(findChild(above, "genrePluginModel").requests[0].kind, "genre_plugins")
        answer(above)
        tryVerify(() => placed.visible)
        tryVerify(() => stacked(above))
        const description = findChild(above, "genreDescription")
        tryCompare(placed, "y", description.y + description.height + Metrics.gap24)
    }
}
