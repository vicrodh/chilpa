import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Patterns"
import "qrc:/qt/qml/app/chilpa/qml/Screens" as Screens

// The sources popover: two columns side by side, the column toggles only
// where the screen has columns, each toggle asking the screen to turn its
// column on or off.
TestCase {
    id: test
    name: "SourcesPopover"
    when: windowShown
    visible: true
    width: 900
    height: 700

    property var asked: []
    SourcesPopover { id: withPanes; panes: ["year", "genre"]; onPaneToggled: (column) => test.asked.push(column) }
    SourcesPopover { id: without }
    property var stars: []
    SourcesPopover { id: forTracks; ratings: test.stars; onRatingsChosen: (chosen) => test.stars = chosen }
    SourcesPopover { id: sourcesOnly; sourcesOnly: true; showAlbumGrouping: false }
    Component { id: libraryFactory; Screens.LibraryScreen { width: test.width; height: test.height } }

    function init() { test.asked = [] }

    function test_favorites_are_a_filter_of_the_library_and_not_of_the_sources() {
        without.open()
        tryVerify(() => without.opened)
        const chip = findChild(without.contentItem, "favoritesOnly")
        verify(chip.visible && !chip.active)
        mouseClick(chip)
        compare(JSON.stringify(Library.asked.pop()), JSON.stringify(["favorite", ""]))
        Library.favoritesOnly = true
        verify(chip.active)
        Library.favoritesOnly = false
        without.close()
        sourcesOnly.open()
        tryVerify(() => sourcesOnly.opened)
        verify(!findChild(sourcesOnly.contentItem, "favoritesOnly").visible)
        sourcesOnly.close()
    }
    function test_a_toggle_asks_for_its_column() {
        withPanes.open()
        tryVerify(() => withPanes.opened)
        const label = findChild(withPanes.contentItem, "paneToggle-label")
        verify(label !== null)
        verify(!label.checked, "label is off by default")
        verify(findChild(withPanes.contentItem, "paneToggle-year").checked, "year is on")
        mouseClick(label)
        compare(test.asked.join(","), "label")
        withPanes.close()
    }
    function test_reordering_in_the_flyout_moves_real_filter_panels_and_persists() {
        SettingsModel.keep("ui.library.columns", JSON.stringify(["year","genre","artist","album"]))
        SettingsModel.panesOpen = true
        const page = createTemporaryObject(libraryFactory,test)
        verify(page)
        const popup = findChild(page,"librarySources")
        popup.open()
        tryVerify(() => popup.opened)
        const up = findChild(popup.contentItem,"paneMoveUp-album")
        verify(up && up.visible && up.enabled)
        mouseClick(up)
        tryVerify(() => JSON.stringify(page.panes) === '["year","genre","album","artist"]')
        compare(JSON.parse(SettingsModel.kept("ui.library.columns")),page.panes)
        function order(screen) {
            const panes = findChild(screen,"libraryFilterPanes"), columns = []
            if (!panes) return columns
            for (const child of panes.children)
                for (const column of child.children || []) if (column.column) columns.push(column)
            return columns.sort((a,b)=>a.x-b.x).map(column=>column.column)
        }
        tryVerify(() => JSON.stringify(order(page)) === JSON.stringify(page.panes))
        popup.close()
        page.visible = false
        const returned = createTemporaryObject(libraryFactory,test)
        tryVerify(() => JSON.stringify(order(returned)) === '["year","genre","album","artist"]')
        SettingsModel.keep("ui.library.columns","")
    }
    function test_artist_and_album_are_available_in_the_compact_selector() {
        withPanes.open()
        tryVerify(() => withPanes.opened)
        for (const name of ["artist", "album"]) {
            const toggle = findChild(withPanes.contentItem, "paneToggle-" + name)
            verify(toggle !== null && toggle.compact)
            mouseClick(toggle)
        }
        compare(test.asked.join(","), "artist,album")
        withPanes.close()
    }

    // Artists: which sources and nothing of a record's quality or format.
    function test_a_screen_of_artists_chooses_only_sources() {
        sourcesOnly.open()
        tryVerify(() => sourcesOnly.opened)
        compare(sourcesOnly.width, without.width / 2, "one column")
        const qualityChip = findText(sourcesOnly.contentItem, "Hi-Res")
        verify(qualityChip !== null && !qualityChip.visible, "no quality chips")
        verify(!findChild(sourcesOnly.contentItem, "ratingsReset").visible, "no Reset that would clear Albums' qualities")
        sourcesOnly.close()
    }
    function findText(item, text) {
        if (item.text === text) return item
        for (const child of item.children || []) { const found = findText(child, text); if (found) return found }
        return null
    }

    function test_no_toggles_where_the_screen_has_no_columns() {
        without.open()
        tryVerify(() => without.opened)
        const label = findChild(without.contentItem, "paneToggle-label")
        verify(label === null || !label.visible || !label.parent.parent.visible, "the toggles stay out of sight")
        without.close()
    }

    // The Tracks screen keeps tracks by their own stars: a toggle a row,
    // five stars down to none, and Reset lets them all go.
    function test_the_tracks_screen_chooses_the_stars_it_keeps() {
        verify(findChild(withPanes.contentItem, "ratingToggle-5") === null || !findChild(withPanes.contentItem, "ratingToggle-5").parent.parent.visible, "only where the screen asks")
        forTracks.open()
        tryVerify(() => forTracks.opened)
        mouseClick(findChild(forTracks.contentItem, "ratingToggle-5"))
        mouseClick(findChild(forTracks.contentItem, "ratingToggle-0"))
        compare(test.stars, [5, 0])
        verify(findChild(forTracks.contentItem, "ratingToggle-5").checked)
        mouseClick(findChild(forTracks.contentItem, "ratingToggle-5"))
        compare(test.stars, [0])
        mouseClick(findChild(forTracks.contentItem, "ratingsReset"))
        compare(test.stars, [])
        forTracks.close()
    }

    function test_it_grows_across_not_down() {
        withPanes.open()
        tryVerify(() => withPanes.opened)
        verify(withPanes.width >= 600, "wide: " + withPanes.width)
        withPanes.close()
    }
}
