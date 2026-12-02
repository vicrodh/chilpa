import QtQuick
import QtTest
import app.chilpa.devices
import app.chilpa.kit
import "../../qml/Components"
import "../../qml/Patterns"
import "../../qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

TestCase {
    id: test
    name: "DeviceChanges"
    when: windowShown
    visible: true
    width: 1280
    height: 900
    Component { id: spyComponent; SignalSpy {} }
    Component { id: reviewComponent; ChangesReview { width: 1100; height: 600; backend: DeviceSync } }
    Component { id: tableComponent; DeviceChanges { width: 1100; height: 400 } }
    readonly property var changes: [
        { path: "Music/a.flac", action: "Copy", title: "Blue Train", artist: "John Coltrane", album: "Blue Train", size: "96 MiB", kind: "media", reason: "selected", reason_label: "", origin: "this", origin_label: "This Chilpa", approval: "", storage: false, playlist: false },
        { path: "Music/b/cover.jpg", action: "Copy", title: "cover.jpg", artist: "Bill Evans Trio", album: "Sunday at the Village Vanguard", size: "412 KiB", kind: "cover", reason: "selected", reason_label: "", origin: "this", origin_label: "This Chilpa", approval: "", storage: false, playlist: false },
        { path: "Music/c.flac", action: "Remove", title: "Part I", artist: "Keith Jarrett", album: "The Köln Concert", size: "402 MiB", kind: "media", reason: "duplicate", reason_label: "Duplicate", origin: "other", origin_label: "Other Chilpa · mini", approval: "other", storage: false, playlist: false },
        { path: "Old/fratres.mp3", action: "Remove", title: "Fratres", artist: "Arvo Pärt", album: "Tabula Rasa", size: "118 MiB", kind: "media", reason: "staged", reason_label: "Chosen in Device", origin: "foreign", origin_label: "Not from Chilpa", approval: "foreign", storage: true, playlist: false }
    ]
    function init() {
        ThemeModel.palette = {"surface.window":"#1b1e20","surface.panel":"#232629","text.primary":"#fcfcfc","text.secondary":"#a1a9b1","text.tertiary":"#6e767e","stroke.hairline":"#34373a","fill.field":"#2b2e30","state.selected":"#34373a","state.stripe":"#212426","row.selected":"#3d2225","accent":"#d8323a","text.onAccent":"#ffffff","status.negative":"#e5606d","status.positive":"#27ae60","overlay.button":"#202020","overlay.ink":"#f0f0f0"}
        ThemeModel.rev++
        DeviceSync.lastAction = []
    }
    function make(component, properties) { const item = createTemporaryObject(component, test, properties || {}); verify(item); return item }
    function spy(target, signalName) { return createTemporaryObject(spyComponent, test, { target: target, signalName: signalName }) }
    function rowAt(list, index) { tryVerify(() => list.itemAtIndex(index) !== null); return list.itemAtIndex(index) }

    function test_each_change_is_one_line_with_its_origin_and_removals_stand_out() {
        const table = make(tableComponent, { rows: test.changes, pages: 2 })
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 4)
        const removal = rowAt(list, 3)
        compare(findChild(removal, "deviceChangeAction").text, "Remove")
        compare(findChild(removal, "deviceChangeReason").text, "Chosen in Device")
        verify(Qt.colorEqual(findChild(removal, "deviceChangeAction").color, Theme.color.statusNegative))
        compare(findChild(removal, "deviceChangeOrigin").text, "Not from Chilpa")
        verify(!Qt.colorEqual(findChild(rowAt(list, 0), "deviceChangeAction").color, Theme.color.statusNegative))
        compare(findChild(rowAt(list, 0), "deviceChangeBy").text, "John Coltrane · Blue Train")
        compare(rowAt(list, 0).height, DeviceLayout.lineHeight)
        const paged = spy(table, "pageAsked")
        mouseClick(findChild(table, "deviceNextPage"))
        compare(paged.signalArguments[0][0], 1)
        table.narrow = true
        compare(findChild(rowAt(list, 3), "deviceChangeOrigin").text, "Not from Chilpa", "a narrow window keeps the origin on a second line")
        verify(findChild(rowAt(list, 3), "deviceChangeOrigin").visible)
        compare(rowAt(list, 3).height, DeviceLayout.stackedLineHeight)
        table.rows = []
        tryCompare(list, "count", 0)
    }

    function test_empty_partial_and_huge_values_stay_inside_the_line() {
        const long = "A very long title that goes on and on ".repeat(20)
        const rows = [
            { path: "x/1", action: "Copy", title: long, artist: long, album: long, size: "9999999999999 GiB", origin_label: long, approval: "", reason_label: long },
            { path: "x/2" }
        ]
        const table = make(tableComponent, { rows: rows, width: 360, narrow: true })
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 2)
        for (let i = 0; i < 2; ++i) {
            const line = rowAt(list, i)
            compare(line.height, DeviceLayout.stackedLineHeight)
            const action = findChild(line, "deviceChangeAction")
            verify(action.x >= 0 && action.x + action.width <= line.width)
            const by = findChild(line, "deviceChangeBy")
            verify(by.width >= 0 && by.mapToItem(line, by.width, 0).x <= line.width)
        }
        compare(findChild(rowAt(list, 1), "deviceChangeAction").text, "")
        verify(table.musicWidth >= 0)
        table.width = 40
        verify(table.musicWidth >= 0 && table.actionWidth >= 0 && table.originWidth >= 0)
    }

    readonly property var removals: [
        { path: "r/1", action: "Remove", title: "A title that is far too long to fit a 360 pixel row beside anything", artist: "Keith Jarrett", album: "The Köln Concert", size: "402 MiB", reason_label: "No longer selected", origin_label: "Other Chilpa · mini", approval: "other" },
        { path: "r/2", action: "Remove", title: "A title that is far too long to fit a 360 pixel row beside anything", artist: "Arvo Pärt", album: "Tabula Rasa", size: "118 MiB", reason_label: "Chosen in Device", origin_label: "Not from Chilpa", approval: "foreign" },
        { path: "r/3", action: "Remove", title: "A title that is far too long to fit a 360 pixel row beside anything", artist: "Bill Evans", album: "Waltz for Debby", size: "9 MiB", reason_label: "Duplicate", origin_label: "This Chilpa", approval: "managed" }
    ]
    function checkWhyAndWhere(table) {
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 3)
        for (let i = 0; i < 3; ++i) {
            const line = rowAt(list, i)
            const reason = findChild(line, "deviceChangeReason")
            verify(reason.visible, "row " + i + " shows its reason")
            verify(!reason.truncated, "the reason of row " + i + " is not elided")
            verify(reason.width >= reason.implicitWidth, "the reason of row " + i + " has its measured width")
            const origin = findChild(line, "deviceChangeOrigin")
            verify(origin.visible && origin.width > 0, "the origin of row " + i + " is visible")
            verify(!origin.truncated, "the origin of row " + i + " is not elided")
            const right = origin.mapToItem(line, origin.width, 0).x
            verify(right <= line.width, "the origin stays inside the row")
        }
    }

    function test_the_why_and_the_where_stay_visible_at_the_width_of_a_player() {
        const table = make(tableComponent, { rows: test.removals, width: 360, narrow: true })
        checkWhyAndWhere(table)
        const list = findChild(table, "deviceChangeList")
        const line = rowAt(list, 0)
        compare(line.height, DeviceLayout.stackedLineHeight)
        const reason = findChild(line, "deviceChangeReason")
        const origin = findChild(line, "deviceChangeOrigin")
        verify(reason.y < origin.y, "the reason is on the first line and the origin on the second")
    }

    function test_the_why_and_the_where_stay_visible_at_a_normal_width() {
        const table = make(tableComponent, { rows: test.removals })
        checkWhyAndWhere(table)
        const line = rowAt(findChild(table, "deviceChangeList"), 0)
        verify(findChild(line, "deviceChangeReason").width > 0)
    }

    function test_a_table_too_tight_for_columns_stacks_its_rows_without_the_narrow_flag() {
        const table = make(tableComponent, { rows: test.removals, width: 500 })
        checkWhyAndWhere(table)
        compare(rowAt(findChild(table, "deviceChangeList"), 0).height, DeviceLayout.stackedLineHeight)
    }

    function test_the_approval_group_is_in_the_accessible_name() {
        const table = make(tableComponent, { rows: test.removals })
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 3)
        verify(rowAt(list, 0).Accessible.name.indexOf("File from another Chilpa") >= 0)
        verify(rowAt(list, 1).Accessible.name.indexOf("File not from Chilpa") >= 0)
        verify(rowAt(list, 2).Accessible.name.indexOf("Managed file") >= 0)
    }

    function test_a_row_reads_as_one_sentence_to_a_screen_reader() {
        const table = make(tableComponent, { rows: test.changes })
        const list = findChild(table, "deviceChangeList")
        tryCompare(list, "count", 4)
        compare(rowAt(list, 3).Accessible.role, Accessible.ListItem)
        compare(rowAt(list, 3).Accessible.name, "Remove · Chosen in Device, Fratres, Arvo Pärt · Tabula Rasa, Not from Chilpa, File not from Chilpa, 118 MiB")
    }

    function test_the_pager_hides_on_one_page() {
        const table = make(tableComponent)
        verify(!findChild(table, "deviceNextPage").visible)
    }

    function test_a_review_shows_its_stage_open_and_names_each_stage_it_passed() {
        const review = make(reviewComponent, { status: { phase: "preparing", busy: true, label: "Reviewing changes…", review_stage: "selection", review_stage_label: "Resolving selected music", review_progress_text: "4 of 12", total: 12, completed: 4, selected_bytes: "", current: "Evening music" } })
        verify(findChild(review, "deviceReviewProgress").visible, "the review's progress is always open")
        compare(findChild(review, "deviceReviewStage").text, "Resolving selected music")
        compare(review.steps.length, 1)
        review.status = { phase: "preparing", busy: true, label: "Reviewing changes…", review_stage: "registry", review_stage_label: "Reading the player's list of synced files", review_progress_text: "", total: 0, completed: 0, selected_bytes: "3.1 GiB", current: "" }
        compare(review.steps.length, 2)
        compare(review.steps[0].count, "4 of 12", "a stage passed keeps its last count")
        verify(findChild(review, "deviceReviewStep_0").done)
        verify(!findChild(review, "deviceReviewStep_1").done)
        review.status = Object.assign({}, review.status, { review_stage: "selection", review_stage_label: "Resolving selected music" })
        compare(review.steps.length, 2, "a stage seen again moves to the end")
        compare(review.steps[1].key, "selection")
        for (let at = 0; at < 20; at++) review.status = Object.assign({}, review.status, { review_stage: "stage-" + at, review_stage_label: "Stage " + at })
        compare(review.steps.length, 16, "at most 16 stages are kept")
        mouseClick(findChild(review, "deviceCancel"))
        compare(DeviceSync.lastAction, ["cancel"])
        review.status = Object.assign({}, review.status, { phase: "cancelling", label: "Cancelling…" })
        verify(!findChild(review, "deviceCancel").enabled)
        compare(findChild(review, "deviceReviewStage").text, "Cancelling…")
    }

    function test_a_review_keeps_its_bar_and_text_inside_its_box_with_odd_values() {
        const long = "A very long stage name ".repeat(40)
        const review = make(reviewComponent, { status: { phase: "preparing", busy: true, review_stage: "a", review_stage_label: long, review_progress_text: "9999999999 of 1", total: 1, completed: 9999999999, selected_bytes: long, current: long } })
        const bar = findChild(review, "deviceReviewBar")
        verify(bar.fill.width <= bar.width, "a count past the total is clamped")
        review.status = { phase: "preparing", review_stage: "a", total: 5, completed: -3 }
        verify(findChild(review, "deviceReviewBar").fill.width >= 0, "a negative count draws nothing")
        review.status = { phase: "preparing", review_stage: "a", total: 0, completed: 4 }
        compare(findChild(review, "deviceReviewBar").fill.width, 0, "an unknown total draws an empty bar")
        review.status = {}
        compare(review.steps.length, 1, "a status with no stage keeps what it had")
        const step = findChild(review, "deviceReviewStep_0")
        verify(step.width <= review.width)
        verify(findChild(review, "deviceCancel").enabled)
    }

    function test_a_review_is_reachable_by_keyboard_and_assistive_technology() {
        const review = make(reviewComponent, { status: { phase: "preparing", busy: true, review_stage: "registry", review_stage_label: "Reading the player's list", review_progress_text: "1 of 2", total: 2, completed: 1 } })
        const cancel = findChild(review, "deviceCancel")
        compare(cancel.Accessible.role, Accessible.Button)
        compare(cancel.Accessible.name, "Cancel")
        const progress = findChild(review, "deviceReviewProgress")
        compare(progress.Accessible.role, Accessible.ProgressBar)
        compare(progress.Accessible.name, "Reading the player's list")
        cancel.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["cancel"])
        DeviceSync.lastAction = []
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, ["cancel"])
        DeviceSync.lastAction = []
        review.status = { phase: "cancelling", review_stage: "registry", label: "Cancelling…" }
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, [], "a cancelling review cannot be cancelled again")
    }

    function test_sixteen_steps_scroll_above_a_cancel_that_stays_visible_at_the_size_of_a_player() {
        const review = make(reviewComponent, { width: 360, height: 558, status: { phase: "preparing", busy: true, review_stage: "s0", review_stage_label: "Stage 0", total: 0, completed: 0 } })
        for (let at = 1; at < 16; at++) review.status = Object.assign({}, review.status, { review_stage: "s" + at, review_stage_label: "Stage " + at })
        compare(review.steps.length, 16)
        const body = findChild(review, "deviceReviewBody")
        const cancel = findChild(review, "deviceCancel")
        tryVerify(() => body.contentHeight > body.height, 1000, "the head and the steps are taller than the box left over")
        verify(body.y + body.height <= cancel.mapToItem(review, 0, 0).y, "the scrolling part ends above Cancel")
        body.contentY = body.contentHeight - body.height
        const last = findChild(review, "deviceReviewStep_15")
        const bottom = last.mapToItem(review, 0, last.height).y
        verify(bottom <= cancel.mapToItem(review, 0, 0).y, "the last step scrolled into view stays above Cancel")
        verify(bottom > 0)
        const at = cancel.mapToItem(review, 0, cancel.height).y
        verify(at <= review.height, "Cancel stays inside the box")
        verify(cancel.visible && cancel.enabled)
    }

    function test_a_long_count_keeps_its_leading_digits() {
        const review = make(reviewComponent, { width: 360, height: 558, status: { phase: "preparing", review_stage: "a", review_stage_label: "A stage with a rather long name for this width", review_progress_text: "12,345 of 120,000" } })
        const count = findChild(review, "deviceReviewStep_0").children.filter(c => c.objectName === "deviceReviewStepCount")[0]
        verify(count, "the count is named")
        verify(count.width >= count.implicitWidth, "the count has its measured width")
        verify(count.elide !== Text.ElideLeft)
    }

    function test_a_new_review_on_the_same_instance_starts_with_no_steps() {
        const review = make(reviewComponent, { status: { phase: "preparing", review_stage: "registry", review_stage_label: "Registry" } })
        review.status = Object.assign({}, review.status, { review_stage: "matching", review_stage_label: "Matching" })
        compare(review.steps.length, 2)
        review.status = { phase: "ready" }
        review.status = { phase: "preparing", review_stage: "covers", review_stage_label: "Covers" }
        compare(review.steps.length, 1, "the old review's stages are gone")
        compare(review.steps[0].key, "covers")
    }
}
