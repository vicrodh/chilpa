import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.pages
import "../../qml/Screens"
import "../../qml" as PageHosts
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme" as KitTheme

// Column filters over a plugin collection list: the copy narrows the rows,
// the header and the trail drive it the way Tracks drives its own.
TestCase {
    id: test
    name: "CollectionFilters"
    when: windowShown
    width: 1000; height: 800
    visible: true
    readonly property string source: "fixture native:saved:all"
    Component { id: pageFactory; SourceCollectionScreen { width: test.width; height: test.height; source: test.source } }
    Component {
        id: routedHostFactory
        KitPatterns.PageTransition {
            width: test.width; height: test.height
            route: "fixture\u001fsource\u001f0\u001fcollection-filters"
            sourceComponent: Component { PageHosts.NativeSourceHost { source: test.source; presentation: ({layout: "collection"}); scrollMemory: parent?.scroll || null } }
        }
    }

    // Six rows in the plugin's order; their titles say where each one sits.
    function six(kind) {
        return [["One", "A", "X", "lossless", true], ["Two", "B", "X", "hires", false], ["Three", "A", "Y", "lossless", false],
                ["Four", "C", "Z", "lossy", false], ["Five", "B", "Y", "lossless", true], ["Six", "A", "Z", "hires", false]]
            .map((row, at) => ({kind: kind, ref: kind + ":" + at, title: row[0], artist: row[1], album: row[2], label: "Imprint " + row[1],
                                year: 1990 + at, quality: row[3], favorite: row[4]}))
    }
    function serve(kind, extra) {
        Sources.pages[source] = JSON.stringify(Object.assign({layout: "collection", plugin: "fixture", title: "Collection", kinds: [kind],
            knownCount: 6, items: six(kind), actions: {favorite: true}}, extra || {}))
        Sources.revision++
    }

    function findItem(item, predicate) {
        if (predicate(item)) return item
        for (const child of item.children || []) { const found = findItem(child, predicate); if (found) return found }
        return null
    }
    function filteringOf(page) { return findItem(page, item => item.copy !== undefined && item.columns !== undefined && item.window !== undefined) }
    function copyOf(page) { return findChild(page, "collectionCopyModel") }
    function listOf(page) { return findItem(page, item => item.selectedIndex !== undefined && item.viewMode !== undefined) }
    function pickerOf(page) { return findChild(page, "tracksColumnFilter") }
    function trailOf(page) { return findChild(page, "collectionFilterTrail") }
    function statusOf(page) { return findChild(page, "collectionCopyStatus") }
    function titles(page) {
        const list = listOf(page), out = []
        for (let at = 0; at < list.scrollView.count; ++at) out.push(JSON.parse(list.collection.entry(at, list.collection.revision)).title)
        return out
    }
    // Records and mixed views open as the list they were left as.
    function open(kind, extra) {
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "list")
        serve(kind, extra)
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => listOf(page) !== null, 1000, "the collection must show as a list")
        const copy = copyOf(page)
        verify(copy, "the page creates its collection copy")
        copy.originals = six(kind)
        tryCompare(page, "restorePending", false)
        return page
    }
    function whole(value) { return Math.abs(value - Math.round(value)) < 0.001 }
    function onWholePixels(item, what) {
        const at = item.mapToItem(null, 0, 0)
        verify(whole(at.x) && whole(at.y), what + " sits at " + at.x + "," + at.y)
    }
    // The page header's column places its children at the next frame: wait until
    // the trail sits its gap under the controls before pointing at anything.
    function laidOut(page) {
        const controls = findItem(page, item => typeof item.applyField === "function")
        tryVerify(() => !trailOf(page).visible
            || Math.round(trailOf(page).mapToItem(page, 0, 0).y - controls.mapToItem(page, 0, controls.height).y) === KitTheme.Metrics.gap10,
            1000, "the trail is placed under the controls")
    }
    function chevronOf(cell) { return findItem(cell, item => item.glyph !== undefined) }

    function init() {
        failOnWarning(/Binding loop detected|Cannot assign|is not a function|ReferenceError|TypeError/)
        KitPrimitives.Visit.kept = ({})
        SettingsModel.preferences = ({})
        SettingsModel.quickViewClick = false
        Navigation.went = []; Navigation.page = ""; Navigation.selectedId = 0
        Sources.pages = ({})
        Sources.revision++
        I18n.choose("en")
    }
    function cleanup() { I18n.choose("en") }
    // The copy's route and filters each time its route changes.
    Connections {
        id: routeWatch
        target: null
        property var seen: []
        function onRouteChanged() { seen = seen.concat([[target.route, target.filters]]) }
    }
    Component { id: spyFactory; SignalSpy {} }
    function barOf(page) { return findItem(page, item => typeof item.show === "function" && item.filtering !== undefined) }
    function actionsOf(page) { return findItem(page, item => typeof item.requestAction === "function") }
    function textIn(item, value) { return findItem(item, child => child.visible && child.text === value) }

    function test_a_column_filter_narrows_the_list_in_plugin_order() {
        const page = open("track")
        const copy = copyOf(page)
        compare(listOf(page).scrollView.count, 6)
        const cell = findChild(page, "collectionColumn-artist")
        mouseClick(cell, cell.width / 2, cell.height / 2)
        const picker = pickerOf(page)
        tryVerify(() => picker.opened)
        compare(picker.field, "artist")
        tryVerify(() => picker.choiceWindow.count === 3, 1000, "the checklist lists the artists of the copy")
        picker.toggle("A")
        picker.apply()
        compare(JSON.parse(copy.filters), {artist: ["A"]})
        compare(filteringOf(page).columns.filters, {artist: ["A"]})
        tryCompare(listOf(page).scrollView, "count", 3)
        compare(listOf(page).collection, copy, "a filtered list reads the copy")
        compare(titles(page), ["One", "Three", "Six"])
        verify(cell.children.length > 0 && chevronOf(cell).glyph === KitTheme.Icons.filter, "a filtered column shows the filter icon")
    }

    function test_choices_leave_out_their_own_column() {
        const page = open("track")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["A"], null)
        const cell = findChild(page, "collectionColumn-album")
        mouseClick(cell, cell.width / 2, cell.height / 2)
        tryVerify(() => pickerOf(page).opened)
        const asked = copy.calls.filter(call => call[0] === "column")
        compare(asked[asked.length - 1], ["column", "album", "", "", JSON.stringify({artist: ["A"]})])
        tryVerify(() => pickerOf(page).choiceWindow.count === 3, 1000, "albums of artist A only: X, Y and Z")
        pickerOf(page).close()
    }

    function test_the_trail_removes_one_filter_and_clears_all() {
        const page = open("track")
        const filtering = filteringOf(page)
        verify(!trailOf(page).visible, "no filter, no trail")
        filtering.columns.apply("artist", ["A"], null)
        filtering.columns.apply("album", ["Z"], null)
        tryCompare(listOf(page).scrollView, "count", 1)
        tryVerify(() => trailOf(page).visible)
        laidOut(page)
        const remove = findChild(findChild(trailOf(page), "tracksActive-artist"), "tracksRemoveFilter")
        mouseClick(remove, remove.width / 2, remove.height / 2)
        compare(filtering.columns.filters, {album: ["Z"]})
        tryCompare(listOf(page).scrollView, "count", 2)
        laidOut(page)
        const clear = findChild(trailOf(page), "tracksClearFilters")
        mouseClick(clear, clear.width / 2, clear.height / 2)
        compare(filtering.columns.filters, {})
        tryVerify(() => !trailOf(page).visible)
        tryCompare(listOf(page).scrollView, "count", 6)
        compare(listOf(page).collection, findChild(page, "nativeCollectionModel"), "unfiltered, the list reads the collection again")
    }

    function test_filters_come_back_after_leaving_the_page() {
        serve("track")
        let router = createTemporaryObject(routedHostFactory, test)
        tryCompare(router, "phase", "content")
        tryVerify(() => router.item?.item && listOf(router.item.item) !== null)
        filteringOf(router.item.item).columns.apply("album", ["Y"], null)
        router.destroy()
        wait(0)
        router = createTemporaryObject(routedHostFactory, test)
        tryCompare(router, "phase", "content")
        tryVerify(() => router.item?.item && listOf(router.item.item) !== null)
        const page = router.item.item
        compare(filteringOf(page).columns.filters, {album: ["Y"]})
        copyOf(page).originals = six("track")
        tryCompare(listOf(page).scrollView, "count", 2)
        compare(titles(page), ["Three", "Five"])
        tryVerify(() => trailOf(page).visible && findChild(trailOf(page), "tracksActive-album") !== null)
    }

    function test_a_half_loaded_copy_says_so() {
        const page = open("track")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["A"], null)
        copy.loaded = 2; copy.complete = false
        tryCompare(statusOf(page), "text", "Filtering 2 loaded rows; the rest are still loading")
        verify(statusOf(page).visible)
        copy.complete = true; copy.limited = true; copy.loaded = 20000
        tryCompare(statusOf(page), "text", "Filtering the first 20000 rows")
        copy.updating = true
        tryCompare(statusOf(page), "text", "Updating the library…")
        copy.error = "The collection could not be read."
        tryCompare(statusOf(page), "text", "The collection could not be read.")
        copy.error = ""; copy.updating = false; copy.limited = false
        tryVerify(() => !statusOf(page).visible, 1000, "a whole copy needs no status line")
    }

    function test_a_pending_copy_keeps_its_rows_and_shows_no_empty_state() {
        const page = open("track")
        const copy = copyOf(page)
        copy.walked = false
        copy.answerLater = true
        filteringOf(page).columns.apply("artist", ["B"], null)
        copy.requestColumn("album", "", "")
        verify(copy.busy, "an answer is pending")
        tryCompare(listOf(page).scrollView, "count", 2)
        compare(titles(page), ["Two", "Five"])
        verify(!findChild(page, "collectionEmpty").visible, "rows on screen are not an empty list")
        copy.originals = []
        tryCompare(listOf(page).scrollView, "count", 0)
        verify(!findChild(page, "collectionEmpty").visible, "a copy still being read is not empty yet")
        compare(statusOf(page).text, "Filtering 0 loaded rows; the rest are still loading")
        copy.settle()
        copy.walked = true
        tryVerify(() => findChild(page, "collectionEmpty").visible, 1000, "a whole copy with no match says so")
    }

    function test_an_errored_copy_keeps_the_trail() {
        const page = open("track")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("quality", ["hires"], null)
        copy.error = "The collection copy could not be opened."
        tryVerify(() => trailOf(page).visible)
        laidOut(page)
        compare(statusOf(page).text, "The collection copy could not be opened.")
        const clear = findChild(trailOf(page), "tracksClearFilters")
        verify(clear.visible && clear.enabled)
        mouseClick(clear, clear.width / 2, clear.height / 2)
        compare(filteringOf(page).columns.filters, {})
    }

    function test_cells_the_rows_lack_do_not_filter() {
        const page = open("track")
        for (const field of ["source", "rating", "format", "bits", "rate"]) {
            const cell = findChild(page, "collectionColumn-" + field)
            verify(!cell || !cell.visible, "the rows have no " + field + " column to filter")
        }
        for (const field of ["index", "time"]) {
            const cell = findChild(page, "collectionColumn-" + field)
            verify(cell.visible && !chevronOf(cell).visible, "the " + field + " column shows no chevron")
        }
        for (const field of ["title", "artist", "album", "quality", "favorite"])
            verify(chevronOf(findChild(page, "collectionColumn-" + field)).visible, field + " can be filtered")
    }

    function test_record_and_feed_cells_filter_their_fields_data() {
        return [{tag: "release", kind: "album", cells: {item: "artist", label: "label", quality: "quality", year: "year"}},
                {tag: "feed", kind: "album", kinds: ["album", "track"], cells: {item: "artist", type: "kind", quality: "quality"}}]
    }
    function test_record_and_feed_cells_filter_their_fields(data) {
        const page = open(data.kind, data.kinds ? {kinds: data.kinds} : null)
        for (const name of Object.keys(data.cells)) {
            const cell = findChild(page, "collectionColumn-" + name)
            verify(chevronOf(cell).visible, name + " shows its chevron")
            mouseClick(cell, cell.width / 2, cell.height / 2)
            tryVerify(() => pickerOf(page).opened)
            compare(pickerOf(page).field, data.cells[name])
            pickerOf(page).close()
            tryVerify(() => !pickerOf(page).visible)
        }
    }

    function test_a_filtered_row_opens_through_the_copy() {
        const page = open("album")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(listOf(page).scrollView, "count", 2)
        laidOut(page)
        const row = listOf(page).scrollView.itemAtIndex(1)
        mouseClick(row, row.width / 2, row.height / 2)
        compare(copy.calls.filter(call => call[0] === "action"), [["action", "copy:4"]])
        tryCompare(Navigation, "selectedId", 5)
        compare(Navigation.page, "album")
    }

    function test_a_moved_row_lets_the_next_click_through() {
        const page = open("album")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(listOf(page).scrollView, "count", 2)
        laidOut(page)
        copy.staleNext = true
        const row = listOf(page).scrollView.itemAtIndex(0)
        mouseClick(row, row.width / 2, row.height / 2)
        tryVerify(() => filteringOf(page) && findItem(page, item => typeof item.requestAction === "function").pendingAction === null)
        compare(Navigation.selectedId, 0, "a moved row opens nothing")
        mouseClick(row, row.width / 2, row.height / 2)
        tryCompare(Navigation, "selectedId", 2)
    }

    function test_a_refresh_while_filtered_goes_to_the_collection() {
        const page = open("track")
        filteringOf(page).columns.apply("artist", ["A"], null)
        tryCompare(listOf(page).scrollView, "count", 3)
        findItem(page, item => typeof item.refreshCollection === "function").refreshCollection()
        verify(findChild(page, "nativeCollectionModel").calls.some(call => call[0] === "refresh"))
    }

    function test_track_filter_icons_sit_on_whole_pixels() {
        const page = open("track")
        filteringOf(page).columns.apply("artist", ["A"], null)
        tryVerify(() => trailOf(page).visible)
        laidOut(page)
        for (const field of ["title", "artist", "album", "quality", "favorite"])
            onWholePixels(chevronOf(findChild(page, "collectionColumn-" + field)), field + " icon")
        onWholePixels(trailOf(page), "trail")
    }

    function test_filter_icons_and_the_trail_sit_on_whole_pixels() {
        const page = open("album")
        filteringOf(page).columns.apply("year", ["1991"], null)
        filteringOf(page).columns.apply("label", ["Imprint B"], null)
        copyOf(page).loaded = 3; copyOf(page).complete = false
        tryVerify(() => trailOf(page).visible && statusOf(page).visible)
        laidOut(page)
        function check(where) {
            for (const name of ["item", "label", "quality", "year"]) onWholePixels(chevronOf(findChild(page, "collectionColumn-" + name)), where + " " + name + " icon")
            // The trail and its first tag. The kit's TrackFilterTag and CompactButton take the width of
            // their text, so the tags after the first and the buttons may fall between pixels, as in Tracks.
            onWholePixels(trailOf(page), where + " trail")
            onWholePixels(findChild(trailOf(page), "tracksActive-label"), where + " first tag")
            onWholePixels(statusOf(page), where + " status")
            const strip = findChild(page, "collectionColumnNames")
            verify(trailOf(page).mapToItem(strip, 0, 0).y >= KitTheme.Metrics.gap10, where + ": the trail keeps its top padding inside the strip")
            const names = findChild(page, "collectionColumn-item").parent
            verify(names.mapToItem(strip, 0, 0).y + names.height <= strip.height, where + ": the names stay inside the strip")
            const status = statusOf(page), trail = trailOf(page)
            verify(status.mapToItem(strip, 0, status.height).y <= trail.mapToItem(strip, 0, 0).y + KitTheme.Metrics.hitMin, where + ": the status stays on the trail's first line")
            verify(status.mapToItem(strip, 0, 0).x >= trail.mapToItem(strip, trail.width, 0).x, where + ": the status does not cover the trail")
            verify(status.mapToItem(strip, status.width, 0).x <= strip.width, where + ": the status stays inside the strip")
        }
        check("at rest")
        const controls = findItem(page, item => typeof item.applyField === "function")
        compare(Math.round(trailOf(page).mapToItem(page, 0, 0).y - controls.mapToItem(page, 0, controls.height).y), KitTheme.Metrics.gap10,
            "the trail sits under the controls where Tracks puts it under its tools")
        const many = six("album").concat(six("album"), six("album"), six("album")).map((item, at) => Object.assign({}, item, {year: 1991, label: "Imprint B", ref: "album:" + at}))
        copyOf(page).originals = many
        tryCompare(listOf(page).scrollView, "count", many.length)
        listOf(page).scrollView.contentY += 600
        wait(50)
        const strip = findChild(page, "collectionColumnNames")
        tryVerify(() => strip.rest < 0, 1000, "the strip pins over the rows")
        compare(strip.y, 0)
        check("pinned")
    }

    // Fix round 1.
    function test_a_column_error_shows_translated() {
        I18n.choose("es")
        const page = open("track")
        const cell = findChild(page, "collectionColumn-title")
        barOf(page).show("bits", cell)
        const picker = pickerOf(page)
        tryVerify(() => picker.opened)
        tryVerify(() => textIn(picker.contentItem, "Esta columna no se puede filtrar.") !== null, 1000,
            "the checklist shows the copy's error in the reader's language")
        picker.close()
    }

    function test_a_new_route_never_carries_the_old_filters() {
        // Each view names its own base, as plugins do: the column state follows the header, not the route.
        Sources.pages["fixture native:saved:other"] = JSON.stringify({layout: "collection", plugin: "fixture", title: "Other", kinds: ["track"],
            base_key: "other", knownCount: 6, items: six("track")})
        const page = open("track", {base_key: "all"})
        const filtering = filteringOf(page)
        filtering.columns.apply("artist", ["A"], null)
        tryCompare(listOf(page).scrollView, "count", 3)
        routeWatch.seen = []
        routeWatch.target = copyOf(page)
        const switches = createTemporaryObject(spyFactory, test, {target: filtering, signalName: "windowChanged"})
        // The page is reused: it leaves, its route changes, and it comes back.
        page.leaving = true
        page.source = "fixture native:saved:other"
        page.leaving = false
        tryVerify(() => listOf(page) && listOf(page).scrollView.count === 6)
        wait(50)
        routeWatch.target = null
        verify(routeWatch.seen.some(step => step[0] === "fixture native:saved:other"), "the copy opens the new route")
        for (const step of routeWatch.seen)
            verify(step[0] !== "fixture native:saved:other" || JSON.parse(step[1]).artist === undefined, "route B opened with view A's filters: " + step[1])
        compare(filtering.columns.filters, {})
        compare(switches.count, 1, "the list changes window once")
    }

    function test_a_window_switch_releases_the_old_lease() {
        const page = open("album")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(listOf(page).scrollView, "count", 2)
        copy.answerLater = true
        actionsOf(page).requestAction(JSON.parse(copy.entry(0, copy.revision)), "menu", 0, 0, false, 0)
        copy.settle()
        verify(JSON.parse(copy.action).lease > 0, "the copy holds a lease")
        filteringOf(page).columns.clear()
        compare(copy.released, 1, "the lease of the window left is released")
        compare(actionsOf(page).pendingAction, null)
    }

    function test_the_rows_stay_put_when_the_copy_completes() {
        const page = open("track")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["A"], null)
        copy.loaded = 2; copy.complete = false
        laidOut(page)
        tryVerify(() => statusOf(page).visible)
        wait(50)
        const row = listOf(page).scrollView.itemAtIndex(0), before = row.mapToItem(page, 0, 0).y
        copy.complete = true
        tryVerify(() => !statusOf(page).visible)
        wait(50)
        compare(row.mapToItem(page, 0, 0).y, before, "the status line takes no height of its own")
    }

    function test_a_filtered_restore_waits_for_the_copy_rows() {
        const route = "fixture\u001fsource\u001f0\u001ffiltered-restore"
        SettingsModel.keep("ui.source.fixture.collection.columns " + source, JSON.stringify({year: ["1991"]}))
        serve("track", {knownCount: 60})
        KitPrimitives.Visit.keep(route, 300)
        const router = createTemporaryObject(routedHostFactory, test, {route: route})
        tryCompare(router, "phase", "content")
        tryVerify(() => router.item?.item && listOf(router.item.item) !== null)
        const page = router.item.item
        wait(80)
        compare(page.restorePending, true, "nothing is restored before the filtered rows exist")
        copyOf(page).originals = Array.from({length: 60}, (_, at) => ({kind: "track", ref: "track:" + at, title: "Song " + at, year: 1991}))
        tryCompare(page, "restorePending", false)
        wait(80)
        const view = page.scrollView
        verify(Math.abs(view.contentY - view.originY + view.topMargin - 300) < 1, "the saved place is restored over the filtered rows: "
            + (view.contentY - view.originY + view.topMargin))
    }

    // Task 7: the grid with filters, and the whole-list double click.
    function gridOf(page) { return findItem(page, item => item.scrollView === page.scrollView && item.windowCount !== undefined) }
    function openGrid() {
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "grid")
        serve("album")
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => gridOf(page) !== null, 1000, "records open as a grid")
        copyOf(page).originals = six("album")
        tryCompare(page, "restorePending", false)
        return page
    }
    function tileTitles(page) {
        const grid = gridOf(page), copy = grid.collection, out = []
        for (let at = 0; at < grid.windowCount; ++at) out.push(JSON.parse(copy.entry(at, copy.revision)).title)
        return out
    }
    function listedOf(page) { return findChild(page, "collectionListedTracks") }
    function doubleClickRow(page, at) {
        const row = listOf(page).scrollView.itemAtIndex(at)
        mouseDoubleClickSequence(row, row.width / 2, row.height / 2)
        return row
    }
    function listPlays(copy) { return copy.calls.filter(call => call[0] === "listPlay") }

    function test_the_grid_shows_the_filtered_set_and_its_trail() {
        const page = openGrid()
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(gridOf(page), "windowCount", 2)
        compare(gridOf(page).collection, copyOf(page), "a filtered grid reads the copy")
        compare(tileTitles(page), ["Two", "Five"])
        tryVerify(() => trailOf(page) && trailOf(page).visible, 1000, "the grid's header shows the trail")
        laidOut(page)
        onWholePixels(trailOf(page), "grid trail")
        const tile = findItem(page, item => String(item).indexOf("CollectionTile_QMLTYPE") === 0 && item.visible)
        const trail = trailOf(page)
        compare(Math.round(tile.mapToItem(page, 0, 0).y - trail.mapToItem(page, 0, trail.height).y),
            KitTheme.Metrics.gap12 + KitTheme.Metrics.cardRing, "the first card keeps its gap under the trail")
    }

    function test_the_grid_trail_removes_a_filter() {
        const page = openGrid()
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(gridOf(page), "windowCount", 2)
        tryVerify(() => trailOf(page) && trailOf(page).visible)
        laidOut(page)
        const remove = findChild(findChild(trailOf(page), "tracksActive-artist"), "tracksRemoveFilter")
        mouseClick(remove, remove.width / 2, remove.height / 2)
        compare(filteringOf(page).columns.filters, {})
        tryCompare(gridOf(page), "windowCount", 6)
    }

    function test_switching_views_keeps_the_filtered_set() {
        const page = open("album")
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(listOf(page).scrollView, "count", 2)
        { const toggle = findChild(page, "collectionViewToggle"); mouseClick(toggle, toggle.width * 3 / 4, toggle.height / 2) }
        tryVerify(() => gridOf(page) !== null, 1000, "the toggle shows the grid")
        tryCompare(gridOf(page), "windowCount", 2)
        compare(tileTitles(page), ["Two", "Five"])
        { const toggle = findChild(page, "collectionViewToggle"); mouseClick(toggle, toggle.width / 4, toggle.height / 2) }
        tryVerify(() => listOf(page) !== null)
        tryCompare(listOf(page).scrollView, "count", 2)
        compare(titles(page), ["Two", "Five"])
    }

    function test_a_double_click_plays_the_filtered_list_from_that_track() {
        const page = open("track")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["A"], null)
        tryCompare(listOf(page).scrollView, "count", 3)
        laidOut(page)
        doubleClickRow(page, 1)
        compare(listPlays(copy), [["listPlay", 2, "track:2"]], "the copy plays from the row's place in the plugin's order")
        const listed = listedOf(page)
        tryCompare(listed, "lastAction", "play")
        compare(listed.lastRow, 1, "the row among the filtered tracks")
        compare(listed.key, JSON.parse(copy.action).key || listed.key)
        verify(listed.key.indexOf("_collection-list:") >= 0, "the listed shelf: " + listed.key)
    }

    function test_an_unfiltered_double_click_plays_the_whole_list() {
        const page = open("track")
        const copy = copyOf(page)
        laidOut(page)
        doubleClickRow(page, 3)
        compare(listPlays(copy), [["listPlay", 3, "track:3"]], "unfiltered, the row's index is its place in the plugin's order")
        tryCompare(listedOf(page), "lastAction", "play")
        compare(listedOf(page).lastRow, 3, "every row is a track: the fourth row is the fourth track")
    }

    function test_a_double_click_before_the_walk_plays_the_page() {
        const page = open("track")
        const copy = copyOf(page)
        copy.walked = false
        doubleClickRow(page, 1)
        compare(listPlays(copy), [], "nothing walked yet: no list play")
        verify(findChild(page, "nativeCollectionModel").calls.some(call => call[0] === "action" && call[1] === "row:1"), "the page plays the row as today")
    }

    function test_a_stale_list_play_falls_back_once() {
        const page = open("track")
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["A"], null)
        tryCompare(listOf(page).scrollView, "count", 3)
        laidOut(page)
        copy.staleNext = true
        doubleClickRow(page, 1)
        tryVerify(() => copy.calls.some(call => call[0] === "action"), 1000, "a moved row falls back to the page's play")
        wait(50)
        compare(listPlays(copy).length, 1, "no second list play")
        compare(copy.calls.filter(call => call[0] === "action"), [["action", "copy:2"]], "one fallback")
    }

    function test_a_second_double_click_while_preparing_is_ignored() {
        const page = open("track")
        const copy = copyOf(page)
        laidOut(page)
        copy.answerLater = true
        const row = doubleClickRow(page, 2)
        tryVerify(() => row.working === true, 1000, "the row shows its list is being prepared")
        doubleClickRow(page, 2)
        doubleClickRow(page, 4)
        compare(listPlays(copy).length, 1, "one list play at a time")
        copy.settle()
        tryCompare(listedOf(page), "lastAction", "play")
        tryVerify(() => row.working === false)
    }
}
