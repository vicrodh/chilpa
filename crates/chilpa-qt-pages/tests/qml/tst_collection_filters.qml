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
            .map((row, at) => ({kind: kind, ref: kind + ":" + at, _host: {card_id: at + 1}, title: row[0], artist: row[1], album: row[2], label: "Imprint " + row[1],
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
        NativePages.copiesAnswerLater = false
        SettingsModel.preferences = ({})
        SettingsModel.quickViewClick = false
        Navigation.went = []; Navigation.page = ""; Navigation.selectedId = 0
        Sources.pages = ({})
        Sources.revision++
        I18n.choose("en")
    }
    function cleanup() {
        I18n.choose("en")
        answers.target = null
        answers.keys = []
        facade.target = null
    }
    // What the facade answers a quiet read (native_collections/worker.rs): the header the
    // source sends now, over the rows as they are.
    Connections {
        id: facade
        target: null
        function onCallsChanged() {
            const model = facade.target, call = model.calls[model.calls.length - 1]
            if (call[0] !== "revalidate") return
            const header = JSON.parse(Sources.pages[test.source])
            delete header.items
            model.document = JSON.stringify(Object.assign(JSON.parse(model.document), {header: header}))
        }
    }
    // The key of each listed shelf the copy answers with, at the moment it answers.
    Connections {
        id: answers
        target: null
        property var keys: []
        function onActionChanged() {
            const answer = JSON.parse(target.action || "{}")
            if (answer.listed === true) keys = keys.concat([answer.key])
        }
    }
    // Watches the copy's listed answers and gives the listed shelf its rows.
    function listing(page, rows) {
        answers.target = copyOf(page)
        listedOf(page).actionRows = rows
        return copyOf(page)
    }
    function tracksOf(page) { return findChild(page, "collectionTracks") }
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
        tryCompare(statusOf(page), "text", "This page could not be read.")
        copy.error = ""; copy.updating = false; copy.limited = false
        tryVerify(() => !statusOf(page).visible, 1000, "a whole copy needs no status line")
    }

    function test_a_pending_copy_keeps_its_rows_and_shows_no_empty_state() {
        const page = open("track")
        const copy = copyOf(page)
        copy.walked = false
        filteringOf(page).columns.apply("artist", ["B"], null)
        copy.answerLater = true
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
        compare(statusOf(page).text, "The copy of this page could not be opened.")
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
            // The trail, each tag and "Clear filters": their widths come from text, rounded up by the kit.
            onWholePixels(trailOf(page), where + " trail")
            for (const name of ["tracksActive-label", "tracksActive-year", "tracksClearFilters"]) {
                const part = findChild(trailOf(page), name)
                onWholePixels(part, where + " " + name)
                verify(part.width % 1 === 0, where + " " + name + " width " + part.width)
            }
            onWholePixels(statusOf(page), where + " status")
            const strip = findChild(page, "collectionColumnNames")
            verify(trailOf(page).mapToItem(strip, 0, 0).y >= KitTheme.Metrics.gap10, where + ": the trail keeps its top padding inside the strip")
            const names = findChild(page, "collectionColumn-item").parent
            verify(names.mapToItem(strip, 0, 0).y + names.height <= strip.height, where + ": the names stay inside the strip")
            const status = statusOf(page), trail = trailOf(page)
            verify(status.mapToItem(strip, 0, status.height).y <= trail.mapToItem(strip, 0, 0).y + KitTheme.Metrics.hitMin, where + ": the status stays on the trail's first line")
            clearOfTheTrail(page, where)
        }
        check("with the status")
        copyOf(page).complete = true
        tryVerify(() => !statusOf(page).visible)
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

    function test_a_column_that_cannot_be_read_says_so_in_the_readers_language() {
        I18n.choose("es")
        const page = open("track"), picker = pickerOf(page)
        barOf(page).show("bits", findChild(page, "collectionColumn-title"))
        tryVerify(() => picker.opened)
        for (const [error, said] of [["The collection copy could not be read.", "No se pudo leer la copia de esta página."], ["Something of a plugin", "Something of a plugin"]]) {
            picker.choiceWindow.fail(error)
            verify(textIn(picker.contentItem, said) !== null, said)
        }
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
        const route = "fixture\u001fsource\u001f0\u001ffiltered-restore\u001f1"
        SettingsModel.keep("ui.source.fixture.collection.columns " + source, JSON.stringify({year: ["1991"]}))
        serve("track", {knownCount: 60})
        // A collection keeps its place per visit, under its route without the tab.
        KitPrimitives.Visit.keep(route.split("\u001f").slice(1).join("\u001f"), 300)
        // The copy answers after a poll, as the real one does.
        NativePages.copiesAnswerLater = true
        const router = createTemporaryObject(routedHostFactory, test, {route: route})
        tryCompare(router, "phase", "content")
        tryVerify(() => router.item?.item && listOf(router.item.item) !== null)
        const page = router.item.item, copy = copyOf(page)
        wait(80)
        compare(listOf(page).collection, copy, "the kept filters are read from the copy before it answers")
        compare(page.restorePending, true, "nothing is restored before the filtered rows exist")
        copy.settle()
        copy.originals = Array.from({length: 60}, (_, at) => ({kind: "track", ref: "track:" + at, title: "Song " + at, year: 1991}))
        tryCompare(page, "restorePending", false)
        wait(80)
        const view = page.scrollView
        verify(Math.abs(view.contentY - view.originY + view.topMargin - 300) < 1, "the saved place is restored over the filtered rows: "
            + (view.contentY - view.originY + view.topMargin))
    }
    // Filters kept for the page are read from the copy at once, before it answers: the
    // collection's own rows are not what the trail says, and no action may reach one of them.
    function test_kept_filters_are_read_from_the_copy_at_once() {
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "list")
        SettingsModel.keep("ui.source.fixture.collection.columns " + source, JSON.stringify({artist: ["A"]}))
        serve("track")
        NativePages.copiesAnswerLater = true
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => listOf(page) !== null, 1000, "the collection must show as a list")
        const copy = copyOf(page)
        wait(80)
        compare(listOf(page).collection, copy, "the kept filters are read from the copy before it answers")
        const before = titles(page)
        verify(!before.includes("Two") && !before.includes("Four"), "no row the filters leave out is shown: " + JSON.stringify(before))
        copy.settle()
        copy.originals = six("track")
        tryCompare(listOf(page).scrollView, "count", 3)
        compare(titles(page), ["One", "Three", "Six"])
    }
    // Opened from kept filters while the source updates, the list reads the copy, which waits
    // for the sync. The collection has rows the page does not draw: the page still reads its
    // source again until the sync ends, and the copy then fills.
    function test_kept_filters_fill_the_copy_once_the_source_stops_updating() {
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "list")
        SettingsModel.keep("ui.source.fixture.collection.columns " + source, JSON.stringify({artist: ["A"]}))
        serve("track", {updating: true, refresh_after_ms: 250})
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => listOf(page) !== null, 1000, "the collection must show as a list")
        const copy = copyOf(page)
        facade.target = findChild(page, "nativeCollectionModel")
        compare(listOf(page).collection, copy, "the kept filters are read from the copy")
        compare(copy.filling, false, "the copy waits while the source updates")
        Sources.pages[source] = JSON.stringify(Object.assign(JSON.parse(Sources.pages[source]), {updating: false}))
        tryVerify(() => page.about.updating === false, 1000, "the header says the sync ended")
        tryCompare(copy, "filling", true, 1000, "the copy fills once the source stops updating")
        copy.originals = six("track")
        tryCompare(listOf(page).scrollView, "count", 3)
        compare(titles(page), ["One", "Three", "Six"])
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
        const copy = listing(page, 3)
        filteringOf(page).columns.apply("artist", ["A"], null)
        tryCompare(listOf(page).scrollView, "count", 3)
        laidOut(page)
        doubleClickRow(page, 1)
        compare(listPlays(copy), [["listPlay", 2, "track:2"]], "the copy plays from the row's place in the plugin's order")
        const listed = listedOf(page)
        tryCompare(listed, "lastAction", "play")
        compare(listed.lastRow, 1, "the row among the filtered tracks")
        compare(answers.keys.length, 1, "one listed answer")
        compare(listed.playedKey, answers.keys[0], "the list played the shelf the copy's answer named")
        verify(/^fixture _collection-action:\d+$/.test(listed.playedKey), "the facade's action key: " + listed.playedKey)
    }

    function test_an_unfiltered_double_click_plays_the_whole_list() {
        const page = open("track")
        const copy = listing(page, 6)
        laidOut(page)
        doubleClickRow(page, 3)
        compare(listPlays(copy), [["listPlay", 3, "track:3"]], "unfiltered, the row's index is its place in the plugin's order")
        tryCompare(listedOf(page), "lastAction", "play")
        compare(listedOf(page).lastRow, 3, "every row is a track: the fourth row is the fourth track")
        compare(listedOf(page).playedKey, answers.keys[0])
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
        const copy = listing(page, 6)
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

    // Fix round 1 of Task 7.
    function test_a_late_list_answer_after_a_window_switch_is_released() {
        const page = open("track")
        const copy = listing(page, 6)
        laidOut(page)
        copy.answerLater = true
        doubleClickRow(page, 3)
        compare(listPlays(copy).length, 1)
        // The count answers at once: the view swaps to the copy while the play still waits.
        copy.answerLater = false
        filteringOf(page).columns.apply("artist", ["A"], null)
        compare(listOf(page).collection, copy)
        const released = copy.released
        copy.settle()
        tryVerify(() => copy.released > released, 1000, "the late answer's lease is given back")
        wait(50)
        compare(answers.keys.length, 1, "the copy did answer")
        compare(listedOf(page).keysLoaded, [], "nothing awaited it: the listed shelf is never read")
        compare(tracksOf(page).keysLoaded.filter(key => key === answers.keys[0]), [], "nor read by the page's tracks")
        verify(listedOf(page).lastAction !== "play", "nothing plays")
    }

    function test_the_listed_shelf_is_loaded_once() {
        const page = open("track")
        const copy = listing(page, 3)
        filteringOf(page).columns.apply("artist", ["A"], null)
        tryCompare(listOf(page).scrollView, "count", 3)
        laidOut(page)
        doubleClickRow(page, 1)
        tryCompare(listedOf(page), "lastAction", "play")
        wait(50)
        const key = answers.keys[0]
        compare(listedOf(page).keysLoaded.filter(seen => seen === key).length, 1, "the listed model reads it")
        compare(tracksOf(page).keysLoaded.filter(seen => seen === key), [], "the page's 100-row tracks never read it")
    }

    // `count` column tags (five by default), on a page `width` wide.
    function wrapped(width, count) {
        serve("track")
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "list")
        const page = createTemporaryObject(pageFactory, test, {width: width})
        tryVerify(() => listOf(page) !== null)
        const copy = copyOf(page)
        copy.originals = six("track")
        tryCompare(page, "restorePending", false)
        // Filters are kept per plugin and view, so a page made after another starts with its filters:
        // clear them, so `count` is the number of tags.
        const columns = filteringOf(page).columns
        columns.clear()
        const all = [["artist", ["A"]], ["album", ["X"]], ["label", ["Imprint A"]], ["year", ["1990"]], ["quality", ["lossless"]]]
        for (const [field, values] of all.slice(0, count || all.length))
            columns.apply(field, values, null)
        tryVerify(() => listOf(page).scrollView.count > 0)
        return page
    }
    // At 560 px three tags took two lines only beside the status; five take two at 400 either way.
    function test_a_wrapped_trail_keeps_its_height_when_the_status_goes_data() {
        return [{tag: "three tags", width: 560, count: 3}, {tag: "five tags", width: 400, count: 5}]
    }
    function test_a_wrapped_trail_keeps_its_height_when_the_status_goes(data) {
        const page = wrapped(data.width, data.count)
        const copy = copyOf(page), trail = trailOf(page)
        copy.loaded = 2; copy.complete = false
        laidOut(page)
        wait(50)
        verify(trail.parent.status !== "", "the status is there before")
        const bar = trail.parent, row = listOf(page).scrollView.itemAtIndex(0)
        const height = bar.height, trailHeight = trail.height, y = row.mapToItem(page, 0, 0).y
        copy.complete = true
        tryCompare(bar, "status", "")
        wait(50)
        compare(trail.height, trailHeight, "the trail wraps the same without the status")
        compare(bar.height, height, "the bar keeps its height")
        compare(row.mapToItem(page, 0, 0).y, y, "the first row stays put")
    }

    // Nothing of the status overlaps a tag or the clear button, or leaves the bar.
    function clearOfTheTrail(page, where) {
        const bar = trailOf(page).parent
        const shown = [statusOf(page), findChild(bar, "collectionCopyStatusMark")].filter(item => item && item.visible && item.width > 0)
        const parts = [findChild(trailOf(page), "tracksClearFilters")]
        for (const field of ["artist", "album", "label", "year", "quality"]) parts.push(findChild(trailOf(page), "tracksActive-" + field))
        for (const item of shown) {
            const at = item.mapToItem(bar, 0, 0)
            verify(at.x >= 0 && at.x + item.width <= bar.width, where + ": " + item.objectName + " stays in the bar at " + at.x)
            onWholePixels(item, where + " " + item.objectName)
            for (const part of parts.filter(part => part && part.visible)) {
                const p = part.mapToItem(bar, 0, 0)
                const apart = at.x + item.width <= p.x || p.x + part.width <= at.x || at.y + item.height <= p.y || p.y + part.height <= at.y
                verify(apart, where + ": " + item.objectName + " overlaps " + part.objectName)
            }
        }
    }
    function test_narrow_widths_keep_the_status_off_the_trail_data() {
        return [{tag: "smallest page", width: 168}, {tag: "narrow", width: 400}, {tag: "wide", width: 1000}]
    }
    function test_narrow_widths_keep_the_status_off_the_trail(data) {
        const page = wrapped(data.width)
        const copy = copyOf(page)
        copy.loaded = 2; copy.complete = false
        wait(80)
        clearOfTheTrail(page, data.tag)
        copy.error = "The collection could not be read."
        wait(50)
        clearOfTheTrail(page, data.tag + " with an error")
    }

    function test_a_filtered_grid_with_nothing_left_says_no_results() {
        const page = openGrid()
        filteringOf(page).columns.apply("artist", ["Nobody"], null)
        tryCompare(gridOf(page), "windowCount", 0)
        const empty = findChild(page, "collectionEmpty")
        tryVerify(() => empty && empty.visible, 1000, "the grid says nothing is left")
        compare(empty.text, "No results")
        verify(trailOf(page) && trailOf(page).visible, "the trail stays, so the filter can be removed")
        verify(trailOf(page).mapToItem(page, 0, 0).y < empty.mapToItem(page, 0, 0).y, "the trail is above it")
    }

    // Placed as Tracks places "No tracks match your search.": centred in the list's room under
    // the column names, on whole pixels.
    function emptyPlacement(page, below, where) {
        const empty = findChild(page, "collectionEmpty"), view = page.scrollView
        tryVerify(() => empty.visible, 1000, where + ": the empty state shows")
        wait(50)
        onWholePixels(empty, where + " empty state")
        const at = empty.mapToItem(view, 0, 0), top = below.mapToItem(view, 0, below.height).y
        const room = view.height - view.bottomMargin - top
        verify(Math.abs(at.x + empty.width / 2 - view.width / 2) <= 1, where + ": centred across at " + at.x)
        verify(Math.abs(at.y + empty.topPadding + empty.contentHeight / 2 - (top + room / 2)) <= 1, where + ": centred in the room under " + below.objectName + ", at " + at.y + " under " + top)
    }
    function test_a_filtered_list_with_no_match_places_no_results_as_tracks() {
        const page = open("track")
        filteringOf(page).columns.apply("artist", ["Nobody"], null)
        tryCompare(listOf(page).scrollView, "count", 0)
        laidOut(page)
        emptyPlacement(page, findChild(page, "collectionColumnNames"), "filtered")
        compare(findChild(page, "collectionEmpty").text, "No results", "a filter that matches nothing")
    }
    function test_an_empty_collection_places_no_results_the_same() {
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "list")
        Sources.pages[source] = JSON.stringify({layout: "collection", plugin: "fixture", title: "Collection", kinds: ["track"], knownCount: 0, items: []})
        Sources.revision++
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => listOf(page) !== null)
        emptyPlacement(page, findChild(page, "collectionColumnNames"), "unfiltered")
        compare(findChild(page, "collectionEmpty").text, "No results", "the wording before column filters (dba6adb0 SourceCollectionScreen.qml:233)")
    }

    // Final fix wave.
    function tileOf(page, token) { return findItem(page, item => item.entry?.rowToken === token && item.expandable === true && item.visible) }
    function openQuick(page, token) {
        tryVerify(() => tileOf(page, token) !== null, 1000, "the card " + token + " is shown")
        tileOf(page, token).quickRequested()
        tryCompare(actionsOf(page), "quickIndex", 0)
        verify(copyOf(page).preview !== "{}" || findChild(page, "nativeCollectionModel").preview !== "{}", "a preview is pinned")
    }
    function test_a_filter_change_closes_the_quick_view_and_releases_its_preview() {
        const page = openGrid()
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(gridOf(page), "windowCount", 2)
        openQuick(page, "copy:1")
        filteringOf(page).columns.apply("year", ["1991"], null)
        tryCompare(actionsOf(page), "quickIndex", -1)
        compare(copy.previewsReleased, 1, "the copy's preview is given back")
    }
    function test_removing_the_last_filter_closes_the_quick_view_on_the_copy() {
        const page = openGrid()
        const copy = copyOf(page), collection = findChild(page, "nativeCollectionModel")
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(gridOf(page), "windowCount", 2)
        openQuick(page, "copy:1")
        filteringOf(page).columns.clear()
        tryCompare(gridOf(page), "windowCount", 6)
        compare(actionsOf(page).quickIndex, -1)
        compare(copy.previewsReleased, 1, "released on the window that pinned it")
        compare(collection.previewsReleased, 0, "nothing to release on the collection")
    }
    function test_the_first_filter_closes_a_quick_view_of_the_collection() {
        const page = openGrid()
        const collection = findChild(page, "nativeCollectionModel")
        openQuick(page, "row:0")
        filteringOf(page).columns.apply("artist", ["B"], null)
        tryCompare(actionsOf(page), "quickIndex", -1)
        compare(collection.previewsReleased, 1)
    }

    function polls(copy) { return copy.calls.filter(call => call[0] === "poll").length }
    function test_a_catalog_change_polls_an_idle_filling_copy() {
        const page = open("track")
        const copy = copyOf(page)
        verify(copy.filling && copy.active)
        const before = polls(copy)
        Sources.revision++
        Sources.revision++
        compare(polls(copy) - before, 2, "one poll per revision change")
        copy.walkOnPoll = true
        Sources.revision++
        verify(copy.busy, "the poll found the collection moved")
        tryVerify(() => polls(copy) - before > 3, 1000, "the clock keeps polling the walk")
        copy.busy = false
        page.leaving = true
        tryCompare(copy, "active", false)
        const idle = polls(copy)
        Sources.revision++
        compare(polls(copy), idle, "an inactive page does not poll")
    }
    function test_a_copy_that_does_not_fill_is_not_polled() {
        const page = open("playlist")
        const copy = copyOf(page)
        compare(copy.filling, false)
        const before = polls(copy)
        Sources.revision++
        compare(polls(copy), before)
    }

    function test_a_list_of_playlists_does_not_walk() {
        const page = open("playlist")
        compare(listOf(page).rowKind, "playlist")
        compare(copyOf(page).filling, false, "no column names and no list play: nothing to walk")
        const tracks = open("track")
        compare(copyOf(tracks).filling, true, "a list of tracks walks")
    }

    function test_no_filters_before_the_route_is_ready() {
        serve("track", {plugin: ""})
        SettingsModel.keep("ui.source..collection.view " + source, "list")
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => listOf(page) !== null)
        wait(50)
        compare(filteringOf(page).ready, false)
        const cell = findChild(page, "collectionColumn-artist")
        verify(cell !== null)
        compare(cell.filter, false, "no plugin: the column is not a filter")
        mouseClick(cell, cell.width / 2, cell.height / 2)
        wait(50)
        verify(!pickerOf(page).visible, "nothing opens")
    }

    // The status: whole text, or the mark in its kept room, or nothing only without a status.
    function markOf(page) { return findChild(page, "collectionCopyStatusMark") }
    function test_the_status_shows_whole_text_or_its_mark() {
        const wide = wrapped(1000, 1)
        copyOf(wide).loaded = 400; copyOf(wide).complete = false
        tryVerify(() => statusOf(wide).visible)
        compare(statusOf(wide).truncated, false, "never cut")
        verify(!markOf(wide).visible)
        clearOfTheTrail(wide, "text")
        // Across widths the text is whole or gone, and the mark stands in for it.
        for (let width = 1000; width >= 560; width -= 20) {
            wide.width = width
            wait(20)
            verify(statusOf(wide).visible !== markOf(wide).visible, width + ": the text or the mark")
            if (statusOf(wide).visible) compare(statusOf(wide).width, Math.ceil(statusOf(wide).implicitWidth), width + ": the whole text")
        }

        const full = wrapped(400, 5)
        copyOf(full).loaded = 400; copyOf(full).complete = false
        wait(50)
        verify(!statusOf(full).visible, "the text does not fit")
        verify(markOf(full).visible, "the mark keeps its room even with a full first line")
        compare(markOf(full).glyph, KitTheme.Icons.infoCircle)
        compare(markOf(full).color, KitTheme.Theme.color.textSecondary)
        clearOfTheTrail(full, "mark")
        const clear = findChild(trailOf(full), "tracksClearFilters")
        compare(clear.mapToItem(trailOf(full), clear.width, 0).x, trailOf(full).width, "Clear filters keeps the right edge")

        copyOf(full).complete = true
        wait(50)
        verify(!statusOf(full).visible && !markOf(full).visible, "nothing only when there is no status")
    }
    function test_a_failed_copy_is_shown_as_a_failure() {
        const full = wrapped(400, 5)
        copyOf(full).error = "The collection could not be read."
        wait(50)
        verify(markOf(full).visible)
        compare(markOf(full).glyph, KitTheme.Icons.alertTriangle)
        compare(markOf(full).color, KitTheme.Theme.color.statusNegative)
        clearOfTheTrail(full, "failed mark")
        const wide = wrapped(1000, 1)
        compare(Object.keys(filteringOf(wide).columns.filters), ["artist"], "one tag, not the first page's five")
        copyOf(wide).error = "The collection could not be read."
        tryVerify(() => statusOf(wide).visible)
        compare(statusOf(wide).color, KitTheme.Theme.color.statusNegative)
        compare(statusOf(wide).truncated, false)
    }

    // A filter keeps the old rows on screen until the copy answers, then shows the new set from the top.
    function test_applying_a_filter_keeps_the_rows_until_the_answer() {
        const many = []
        for (let at = 0; at < 60; ++at) many.push({kind: "track", ref: "track:" + at, title: "Song " + at, artist: at % 2 ? "A" : "B", album: "X", year: 1990, quality: "lossless"})
        Sources.pages[source] = JSON.stringify({layout: "collection", plugin: "fixture", title: "Collection", kinds: ["track"], knownCount: 60, items: many, actions: {}})
        Sources.revision++
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "list")
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => listOf(page) !== null)
        const copy = copyOf(page)
        copy.originals = many
        tryCompare(page, "restorePending", false)
        const view = listOf(page).scrollView
        tryCompare(view, "count", 60)
        view.contentY += 400
        wait(50)
        const y = view.contentY
        copy.answerLater = true
        filteringOf(page).columns.apply("artist", ["A"], null)
        wait(80)
        compare(view.contentY, y, "the place holds while the copy answers")
        for (const row of view.contentItem.children)
            if (row.entry !== undefined && row.visible && row.y + row.height > view.contentY && row.y < view.contentY + view.height)
                verify(!!row.entry.title, "an old row is still drawn at " + row.y)
        copy.answerLater = false
        copy.settle()
        tryCompare(view, "count", 30)
        wait(50)
        compare(view.contentY, view.originY - view.topMargin, "a new filter set starts at the top, as Tracks")
        const first = view.itemAtIndex(0)
        compare(first.entry.title, "Song 1")
    }

    // A list of `count` tracks, every other one by artist "A".
    function openLong(count) {
        const many = []
        for (let at = 0; at < count; ++at) many.push({kind: "track", ref: "track:" + at, title: "Song " + at, artist: at % 2 ? "A" : "B", album: at % 3 ? "X" : "Y", year: 1990, quality: "lossless"})
        Sources.pages[source] = JSON.stringify({layout: "collection", plugin: "fixture", title: "Collection", kinds: ["track"], knownCount: count, items: many, actions: {}})
        Sources.revision++
        SettingsModel.keep("ui.source.fixture.collection.view " + source, "list")
        const page = createTemporaryObject(pageFactory, test)
        tryVerify(() => listOf(page) !== null)
        copyOf(page).originals = many
        tryCompare(page, "restorePending", false)
        return page
    }
    function visibleTitles(view) {
        const out = []
        for (const row of view.contentItem.children)
            if (row.entry !== undefined && row.visible && row.y + row.height > view.contentY && row.y < view.contentY + view.height) out.push(row.entry.title || "")
        return out
    }

    // Second pass, item 1: far down a long list, a new filter set shows its own top rows at once.
    // From the apply until the copy answers, the rows far down stay as they were, where they were;
    // the answer brings the new set's top rows and the list goes there.
    function applyFromFarDown(page, field, values) {
        const copy = copyOf(page), view = listOf(page).scrollView
        view.contentY += 160 * listOf(page).rowHeight
        tryVerify(() => visibleTitles(view).length > 0 && visibleTitles(view).every(title => title !== ""), 2000, "the rows far down are read")
        const y = view.contentY
        copy.answerLater = true
        filteringOf(page).columns.apply(field, values, null)
        copy.answerLater = false
        for (let frame = 0; frame < 6; ++frame) {
            wait(16)
            compare(view.contentY, y, "the list stays where it was until the answer")
            const shown = visibleTitles(view)
            verify(shown.length > 0 && shown.every(title => title !== ""), "no row is blank before the answer: " + JSON.stringify(shown))
        }
        copy.settle()
        tryCompare(view, "contentY", view.originY - view.topMargin, 1000, "the new set starts at the top")
        wait(50)
        const shown = visibleTitles(view)
        verify(shown.length > 0)
        verify(shown.every(title => title !== ""), "every row at the top came with the answer: " + JSON.stringify(shown))
        return view
    }
    function test_a_new_filter_set_from_far_down_shows_its_top_rows() {
        const page = openLong(600)
        copyOf(page).windowed = true
        filteringOf(page).columns.apply("album", ["X"], null)
        tryCompare(listOf(page).scrollView, "count", 400)
        compare(applyFromFarDown(page, "artist", ["A"]).count, 200)
    }
    function test_a_first_filter_from_far_down_keeps_the_rows_until_the_copy_answers() {
        const page = openLong(600)
        copyOf(page).windowed = true
        compare(listOf(page).collection, filteringOf(page).collection, "unfiltered, the list reads the collection")
        compare(applyFromFarDown(page, "artist", ["A"]).count, 300)
        compare(listOf(page).collection, copyOf(page), "the answer swaps in the copy")
    }

    // Second pass, item 3: a filter change that sends the copy no select leaves nothing waiting,
    // so a later revision (a heart's walk) does not move the list.
    function test_a_filter_change_without_a_select_keeps_the_place() {
        const page = openLong(120)
        const copy = copyOf(page)
        filteringOf(page).columns.apply("artist", ["A"], null)
        const view = listOf(page).scrollView
        tryCompare(view, "count", 60)
        view.contentY += 600
        wait(50)
        const y = view.contentY
        // The copy keeps its filters: it sends no select for the next change.
        copy.filters = copy.filters
        filteringOf(page).columns.apply("album", ["X"], null)
        wait(50)
        copy.revision++
        wait(50)
        compare(view.contentY, y, "nothing waited for an answer, so nothing moved")
    }

    // The text-or-mark choice holds for a walk: it is made against the widest count, not the current one.
    TextMetrics { id: meter; font.pointSize: KitTheme.Type.meta }
    function loadingText(count) { meter.text = "Filtering " + count + " loaded rows; the rest are still loading"; return Math.ceil(meter.advanceWidth) }
    function statusShape(page) { return statusOf(page).visible ? "text" : markOf(page).visible ? "mark" : "" }
    function test_the_status_shape_holds_while_a_walk_loads() {
        const page = wrapped(1000, 1)
        const copy = copyOf(page), bar = trailOf(page).parent
        copy.loaded = 100; copy.complete = false
        wait(50)
        const short = loadingText(100), widest = loadingText(20000)
        verify(widest - short >= 4, "the widest count is wider: " + short + " " + widest)
        // A width where 100 rows would fit as text but 20,000 would not.
        page.width = 1000 - (bar.room - (short + Math.floor((widest - short) / 2)))
        wait(50)
        verify(bar.room >= short && bar.room < widest, "room " + bar.room + " between " + short + " and " + widest)
        for (const count of [100, 900, 1000, 12000]) {
            copy.loaded = count
            wait(20)
            compare(statusShape(page), "mark", count + " loaded: the mark, for the whole walk")
        }
        page.width = 1000
        for (const count of [100, 900, 1000, 12000]) {
            copy.loaded = count
            wait(20)
            compare(statusShape(page), "text", count + " loaded: the text, for the whole walk")
        }
    }
    // The status sits the trail's own gap before "Clear filters", as the tags do.
    function test_the_status_keeps_the_trails_gap_before_clear_filters() {
        const page = wrapped(1000, 1)
        copyOf(page).loaded = 100; copyOf(page).complete = false
        tryVerify(() => statusOf(page).visible)
        const trail = trailOf(page), clear = findChild(trail, "tracksClearFilters")
        const gap = item => clear.mapToItem(trail, 0, 0).x - item.mapToItem(trail, item.width, 0).x
        compare(gap(statusOf(page)), KitTheme.Metrics.gap8, "the text")
        const full = wrapped(400, 5)
        copyOf(full).loaded = 100; copyOf(full).complete = false
        tryVerify(() => markOf(full).visible)
        const fullTrail = trailOf(full), fullClear = findChild(fullTrail, "tracksClearFilters")
        compare(fullClear.mapToItem(fullTrail, 0, 0).x - markOf(full).mapToItem(fullTrail, markOf(full).width, 0).x, KitTheme.Metrics.gap8, "the mark")
    }
}
