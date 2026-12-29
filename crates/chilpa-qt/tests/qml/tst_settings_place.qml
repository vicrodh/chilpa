import QtQuick
import QtTest
import app.chilpa
import "../../qml/Screens"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as Kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

// Settings keeps the place of the list the user scrolls. A search hides the
// section's list and takes its model away: the place stays the section's, as
// QBZ reports nothing from a list that is not live. Plugins, servers and
// developer tools scroll lists of their own, and those keep the place.
TestCase {
    name: "SettingsPlace"
    when: windowShown
    visible: true
    width: 1280; height: 720
    SettingsScreen { id: page; anchors.fill: parent; routeSection: "appearance" }
    Kit.ScrollMemory { id: memory; viewport: page.scrollView; key: "settings-place" }
    function test_a_search_leaves_the_sections_place_alone() {
        const list = page.scrollView, rows = list.model
        for (let at = 0; at < 80; ++at)
            rows.append({rowKind: 1, key: "appearance.row" + at, title: "Row " + at, description: "", control: "toggle", action: "", value: "false", options: [], optionValues: [], marks: []})
        tryVerify(() => list.contentHeight > list.height + 900, 5000, "the section has room to scroll")
        list.contentY = list.originY - list.topMargin + 900
        compare(KitPrimitives.Visit.recall("settings-place", -1), 900)
        findChild(page, "settingsSearch").text = "theme"
        tryVerify(() => !list.visible)
        wait(50)
        compare(KitPrimitives.Visit.recall("settings-place", -1), 900, "the search does not replace the section's place")
        findChild(page, "settingsSearch").text = ""
        rows.clear()
    }
    // The page stays when the section changes, and nothing typed goes with it.
    function test_another_section_starts_without_the_search() {
        findChild(page, "settingsSearch").text = "theme"
        page.routeSection = "audio"
        compare(findChild(page, "settingsSearch").text, "")
        verify(page.scrollView.visible)
        page.routeSection = "appearance"
    }
    function test_each_section_names_the_list_it_scrolls_data() { return [{tag: "plugins"}, {tag: "sources"}, {tag: "developers"}] }
    function test_each_section_names_the_list_it_scrolls(data) {
        page.routeSection = data.tag
        tryVerify(() => page.scrollView && page.scrollView.visible && page.scrollView.contentY !== undefined, 5000, "the section's own list is the page's scroll")
        page.routeSection = "appearance"
    }
}
