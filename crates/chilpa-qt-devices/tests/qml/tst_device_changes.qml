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
    Component { id: readyComponent; ChangesReady { width: 1100; height: 700; backend: DeviceSync } }
    Component { id: progressComponent; ChangesProgress { width: 1100; height: 700; backend: DeviceSync } }
    Component { id: changesPaneComponent; DeviceChangesPane { width: 1100; height: 700; backend: DeviceSync } }
    Component { id: beforeComponent; ChangesBefore { width: 1100; height: 600; backend: DeviceSync } }
    Component { id: tableComponent; DeviceChanges { width: 1100; height: 400 } }
    readonly property var changes: [
        { path: "Music/a.flac", action: "Copy", title: "Blue Train", artist: "John Coltrane", album: "Blue Train", size: "96 MiB", kind: "media", reason: "selected", reason_label: "", origin: "this", origin_label: "This Chilpa", approval: "", storage: false, playlist: false },
        { path: "Music/b/cover.jpg", action: "Copy", title: "cover.jpg", artist: "Bill Evans Trio", album: "Sunday at the Village Vanguard", size: "412 KiB", kind: "cover", reason: "selected", reason_label: "", origin: "this", origin_label: "This Chilpa", approval: "", storage: false, playlist: false },
        { path: "Music/c.flac", action: "Remove", title: "Part I", artist: "Keith Jarrett", album: "The Köln Concert", size: "402 MiB", kind: "media", reason: "duplicate", reason_label: "Duplicate", origin: "other", origin_label: "Other Chilpa · mini", approval: "other", storage: false, playlist: false },
        { path: "Old/fratres.mp3", action: "Remove", title: "Fratres", artist: "Arvo Pärt", album: "Tabula Rasa", size: "118 MiB", kind: "media", reason: "staged", reason_label: "Chosen in Device", origin: "foreign", origin_label: "Not from Chilpa", approval: "foreign", storage: true, playlist: false }
    ]
    readonly property var space: ({ capacity: 1000, available: 400, "this": 300, other: 200, foreign: 100, complete: true, capacity_text: "1000 B", available_text: "400 B", this_text: "300 B", other_text: "200 B", foreign_text: "100 B", labels: { "this": "This Chilpa", other: "Other Chilpa", foreign: "Not from Chilpa", free: "Free" } })
    readonly property var reviewed: ({ phase: "review", label: "Ready to sync", plan: "first", can_sync: true, summary: "2 to copy · 0 to update · 3 to remove · 12 unchanged", required: "2.4 GiB",
        copies: 2, updates: 0, removals: 3, removals_managed: 1, removals_other: 1, removals_foreign: 1,
        approval_labels: { managed: "I approve removing 1 managed file", other: "I approve removing 1 file from another Chilpa", foreign: "I approve removing 1 file not from Chilpa" },
        covers: 4, covers_missing: ["Bare album"], left_out: ["The Width Of A Circle", "All The Madmen"], left_out_count: 2, duplicates: 6, adopted_text: "12 files already on the player", kept_staged: 1, kept_covers: 3,
        copy_bytes: 300, removal_bytes: 100, copy_bytes_text: "300 B", available_after: 200, available_after_text: "200 B free after sync", review_note: "" })
    readonly property var stagedDevice: ({ staged_count: 2, staged_bytes: "158 MiB", staged: [{ path: "Old/fratres.mp3", storage: true, title: "Fratres", origin: "foreign", origin_label: "Not from Chilpa", size: "118 MiB" },
        { path: "Music/x.flac", storage: false, title: "Part I", origin: "other", origin_label: "Other Chilpa · mini", size: "40 MiB" }] })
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

    // A review can write the player's list of synced files: it promises only the music.
    function test_a_review_promises_only_what_it_keeps() {
        const review = make(reviewComponent, { status: { phase: "preparing", busy: true, review_stage: "registry", review_stage_label: "Reading the player's list of synced files" } })
        compare(findChild(review, "deviceReviewNote").text, "Your music on the player stays as it is while Chilpa reviews.")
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

    function test_ready_asks_one_approval_per_origin_it_removes_from() {
        const ready = make(readyComponent, { status: test.reviewed, rows: test.changes, document: { page_count: 1 } })
        const sync = findChild(ready, "deviceSyncNow")
        verify(!sync.enabled)
        const managed = findChild(ready, "deviceApproveRemovals"), other = findChild(ready, "deviceApproveOther"), foreign = findChild(ready, "deviceApproveForeign")
        compare(managed.text, "I approve removing 1 managed file")
        mouseClick(managed)
        verify(!sync.enabled)
        mouseClick(other)
        verify(!sync.enabled, "every group with removals is approved before syncing")
        mouseClick(foreign)
        verify(sync.enabled)
        mouseClick(sync)
        compare(DeviceSync.lastAction, ["apply", "first", true, true, true, false])
        ready.status = Object.assign({}, test.reviewed, { plan: "second" })
        verify(!managed.checked && !other.checked && !foreign.checked, "a new review asks again")
        verify(!sync.enabled)
        ready.status = Object.assign({}, test.reviewed, { plan: "third", removals: 0, removals_managed: 0, removals_other: 0, removals_foreign: 0 })
        verify(!findChild(ready, "deviceApprovals").visible)
        verify(sync.enabled)
        ready.status = Object.assign({}, ready.status, { can_sync: false })
        verify(!sync.enabled, "nothing to sync, nothing to press")
    }
    readonly property var groupNames: ["managed", "other", "foreign"]
    readonly property var groupObjects: ({ managed: "deviceApproveRemovals", other: "deviceApproveOther", foreign: "deviceApproveForeign" })
    readonly property var groupLabels: ({ managed: "I approve removing 2 managed files", other: "I approve removing 3 files from another Chilpa", foreign: "I approve removing 4 files not from Chilpa" })
    function groupStatus(present, plan) {
        const counts = { managed: present.includes("managed") ? 2 : 0, other: present.includes("other") ? 3 : 0, foreign: present.includes("foreign") ? 4 : 0 }
        return Object.assign({}, test.reviewed, { plan: plan, removals: counts.managed + counts.other + counts.foreign, removals_managed: counts.managed, removals_other: counts.other, removals_foreign: counts.foreign, approval_labels: test.groupLabels })
    }

    function test_each_group_alone_gates_the_sync_and_is_sent_in_its_own_slot() {
        // The apply slots are (managed, other, foreign): a lone group lands in its own position.
        const slots = { managed: [true, false, false], other: [false, true, false], foreign: [false, false, true] }
        for (const group of test.groupNames) {
            const ready = make(readyComponent, { status: test.groupStatus([group], "only-" + group), rows: test.changes, document: { page_count: 1 } })
            const sync = findChild(ready, "deviceSyncNow")
            for (const other of test.groupNames) {
                const box = findChild(ready, test.groupObjects[other])
                compare(box.visible, other === group, group + " alone: approval " + other + " visibility")
            }
            const box = findChild(ready, test.groupObjects[group])
            compare(box.text, test.groupLabels[group], group + " names its own group and count")
            verify(!sync.enabled, group + " alone: Sync now waits for its approval")
            mouseClick(box)
            verify(box.checked, group)
            verify(sync.enabled, group + " alone: Sync now opens once approved")
            mouseClick(findChild(ready, "deviceVerifyCopies"))
            mouseClick(sync)
            compare(DeviceSync.lastAction, ["apply", "only-" + group].concat(slots[group], [true]), group + " alone: apply argument order")
            DeviceSync.lastAction = []
            mouseClick(box)
            verify(!sync.enabled, group + " alone: unchecking closes Sync now again")
        }
    }

    function test_with_all_three_groups_each_one_left_unchecked_keeps_sync_closed() {
        const ready = make(readyComponent, { status: test.groupStatus(test.groupNames, "all"), rows: test.changes, document: { page_count: 1 } })
        const sync = findChild(ready, "deviceSyncNow")
        for (const group of test.groupNames) {
            compare(findChild(ready, test.groupObjects[group]).text, test.groupLabels[group], group + " label")
            verify(findChild(ready, test.groupObjects[group]).visible, group)
        }
        for (const left of test.groupNames) {
            for (const group of test.groupNames) {
                const box = findChild(ready, test.groupObjects[group])
                if (box.checked !== (group !== left)) mouseClick(box)
            }
            verify(!sync.enabled, "Sync now stays closed while " + left + " is unchecked")
        }
        for (const group of test.groupNames) {
            const box = findChild(ready, test.groupObjects[group])
            if (!box.checked) mouseClick(box)
        }
        verify(sync.enabled, "Sync now opens with all three approved")
        mouseClick(sync)
        compare(DeviceSync.lastAction, ["apply", "all", true, true, true, false])
    }

    function test_ready_says_what_the_review_adds_and_the_space_it_leaves() {
        const ready = make(readyComponent, { status: test.reviewed, rows: test.changes, document: { page_count: 1 }, device: { loaded: true, space: test.space } })
        const lines = ["deviceReadyCovers", "deviceReadyCoversMissing", "deviceReadyLeftOut", "deviceReadyDuplicates", "deviceReadyAdopted", "deviceReadyKept", "deviceReadyKeptCovers"]
        for (const name of lines) verify(findChild(ready, name).visible, name)
        compare(findChild(ready, "deviceReadyCovers").text, "4 albums get a cover.jpg: their cover is not inside the files.")
        // The pictures already on the player stay, and the review says so.
        compare(findChild(ready, "deviceReadyKeptCovers").text, "3 albums keep the picture already on the player")
        ready.status = Object.assign({}, test.reviewed, { kept_covers: 1 })
        compare(findChild(ready, "deviceReadyKeptCovers").text, "1 album keeps the picture already on the player")
        ready.status = test.reviewed
        compare(findChild(ready, "deviceReadyCoversMissing").text, "No cover to copy for: Bare album")
        // Music with no file at hand is named, and the review goes on without it.
        compare(findChild(ready, "deviceReadyLeftOut").text, "2 tracks are not copied this time, their files are not at hand: The Width Of A Circle, All The Madmen")
        ready.status = Object.assign({}, test.reviewed, { left_out: ["The Width Of A Circle"], left_out_count: 21 })
        compare(findChild(ready, "deviceReadyLeftOut").text, "21 tracks are not copied this time, their files are not at hand: The Width Of A Circle, …")
        ready.status = test.reviewed
        compare(findChild(ready, "deviceReadySummary").text, "2 to copy · 0 to update · 3 to remove · 12 unchanged · 2.4 GiB required")
        const capacity = findChild(ready, "deviceReadyCapacity")
        verify(capacity.visible)
        compare(capacity.freeText, "200 B free after sync")
        compare(capacity.adding, 200)
        tryCompare(findChild(ready, "deviceChangeList"), "count", 4)
        ready.status = Object.assign({}, test.reviewed, { covers: 0, covers_missing: [], left_out: [], left_out_count: 0, duplicates: 0, adopted_text: "", kept_staged: 0, kept_covers: 0 })
        for (const name of lines) verify(!findChild(ready, name).visible, name)
    }
    function test_copy_verification_defaults_off_and_resets_for_a_new_review() {
        const ready = make(readyComponent, { status: Object.assign({}, test.reviewed, { removals: 0, removals_managed: 0, removals_other: 0, removals_foreign: 0 }), document: { page_count: 1 } })
        const option = findChild(ready, "deviceVerifyCopies")
        verify(option.visible && option.enabled)
        compare(option.checked, false)
        mouseClick(findChild(ready, "deviceSyncNow"))
        compare(DeviceSync.lastAction, ["apply", "first", false, false, false, false])
        mouseClick(option)
        mouseClick(findChild(ready, "deviceSyncNow"))
        compare(DeviceSync.lastAction, ["apply", "first", false, false, false, true])
        ready.status = Object.assign({}, ready.status, { plan: "second", copies: 0, updates: 0 })
        compare(option.checked, false)
        verify(!option.enabled)
    }
    function test_a_quick_review_says_so_beside_sync_now() {
        const ready = make(readyComponent, { status: Object.assign({}, test.reviewed, { review_note: "Quick review by size" }), document: { page_count: 2 } })
        compare(findChild(ready, "deviceReadyNote").text, "Quick review by size")
        mouseClick(findChild(ready, "deviceNextPage"))
        compare(DeviceSync.lastAction, ["page", 1])
        ready.status = test.reviewed
        compare(findChild(ready, "deviceReadyNote").text, "Original music files")
    }
    function inside(ready, name) {
        const item = findChild(ready, name)
        verify(item, name)
        const at = item.mapToItem(ready, 0, 0)
        verify(at.y >= 0 && at.y + item.height <= ready.height + 1, name + " is inside the box: y " + at.y + " height " + item.height + " of " + ready.height)
        verify(at.x >= 0 && at.x + item.width <= ready.width + 1, name + " is inside the box horizontally")
        return item
    }
    function test_a_short_screen_keeps_the_list_and_the_footer_usable() {
        for (const size of [[360, 558], [1000, 758]]) {
            const ready = make(readyComponent, { width: size[0], height: size[1], narrow: size[0] < 500, status: test.reviewed, rows: test.changes, document: { page_count: 1 }, device: { loaded: true, space: test.space } })
            const list = inside(ready, "deviceChangeList")
            verify(list.height >= DeviceLayout.stackedLineHeight * 2, "the list shows two rows at " + size + ": " + list.height)
            inside(ready, "deviceApproveRemovals")
            inside(ready, "deviceSyncNow")
            const foot = findChild(ready, "deviceSyncNow").mapToItem(ready, 0, 0).y
            verify(list.mapToItem(ready, 0, list.height).y <= foot, "the footer does not cover the list at " + size)
        }
    }
    function test_empty_huge_and_unknown_values_stay_inside_the_box() {
        const long = "Very long ".repeat(60)
        const ready = make(readyComponent, { width: 360, height: 558, narrow: true, status: Object.assign({}, test.reviewed, { label: long, copy_bytes: 1e18, removal_bytes: -5, available_after: -1, available_after_text: long, covers_missing: [long], approval_labels: { managed: long, other: long, foreign: long } }), rows: [], document: {}, device: { loaded: true, space: {} } })
        const capacity = findChild(ready, "deviceReadyCapacity")
        verify(capacity.adding >= 0)
        verify(findChild(ready, "deviceReadyTitle").width <= ready.width)
        inside(ready, "deviceSyncNow")
        inside(ready, "deviceApproveForeign")
        ready.status = {}
        verify(!findChild(ready, "deviceSyncNow").enabled)
        verify(!findChild(ready, "deviceApprovals").visible)
        verify(findChild(ready, "deviceReadyCapacity").visible)
        ready.busy = true
        verify(!findChild(ready, "deviceVerifyCopies").enabled)
    }
    function test_a_sync_in_progress_says_how_far_it_is_and_can_be_cancelled() {
        const progress = make(progressComponent, { busy: true, rows: test.changes, document: { page_count: 1, can_review: true }, status: { phase: "transferring", busy: true, label: "Syncing music…", total: 131, completed: 46, progress: 0.35, progress_text: "46 of 131 files · 1.2 GiB", current: "Locomotion" } })
        compare(findChild(progress, "deviceProgressTitle").text, "Syncing music…")
        compare(findChild(progress, "deviceProgressText").text, "46 of 131 files · 1.2 GiB")
        verify(findChild(progress, "deviceProgressLeave").visible)
        verify(findChild(progress, "deviceChangeList").visible)
        mouseClick(findChild(progress, "deviceCancel"))
        compare(DeviceSync.lastAction, ["cancel"])
        progress.status = Object.assign({}, progress.status, { phase: "cancelling", label: "Cancelling…" })
        verify(!findChild(progress, "deviceCancel").enabled)
    }
    function test_the_last_sync_says_what_it_did_and_offers_the_player_and_a_new_review() {
        const progress = make(progressComponent, { rows: test.changes, document: { page_count: 1, can_review: true }, status: { phase: "done", busy: false, label: "Sync complete", summary: "120 to copy · 3 to update · 6 to remove · 400 unchanged", covers: 4, total: 129, completed: 129, progress: 1, progress_text: "129 of 129 files · 3.1 GiB" } })
        verify(findChild(progress, "deviceProgressSummary").visible)
        compare(findChild(progress, "deviceProgressCovers").text, "4 albums got their cover on the player.")
        const asked = spy(progress, "deviceAsked")
        mouseClick(findChild(progress, "deviceSeePlayer"))
        compare(asked.count, 1)
        mouseClick(findChild(progress, "deviceReviewAgain"))
        compare(DeviceSync.lastAction, ["preview", false])
        verify(!findChild(progress, "deviceCancel").visible)
    }
    function test_the_three_numbers_filter_the_list() {
        const ready = make(readyComponent, { status: test.reviewed, rows: test.changes, document: { page_count: 1, change_shown: "" } })
        const copy = findChild(ready, "deviceTotal_copy"), update = findChild(ready, "deviceTotal_update"), remove = findChild(ready, "deviceTotal_remove")
        compare([copy, update, remove].map(item => findChild(item, "deviceTotalCount").text), ["2", "0", "3"])
        verify(!update.enabled, "a kind with none takes no press")
        DeviceSync.lastAction = []
        mouseClick(update)
        compare(DeviceSync.lastAction, [])
        mouseClick(remove)
        compare(DeviceSync.lastAction, ["show", "remove"])
        verify(!remove.chosen)
        ready.document = { page_count: 1, change_shown: "remove" }
        verify(remove.chosen && !copy.chosen)
        copy.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["show", "copy"])
    }
    function test_a_review_warns_of_what_may_be_a_mistake() {
        const ready = make(readyComponent, { status: test.reviewed, rows: test.changes, document: { page_count: 1 } })
        verify(!findChild(ready, "deviceReadyLeaving").visible)
        verify(!findChild(ready, "deviceReadyTooLarge").visible)
        ready.status = Object.assign({}, test.reviewed, { leaving_warning: "30 of the 40 songs this computer keeps there will leave the player.", too_large: ["A long set"], too_large_count: 2 })
        verify(findChild(ready, "deviceReadyLeaving").visible)
        compare(findChild(ready, "deviceReadyTooLarge").text, "2 tracks are over 4 GB, more than this storage's FAT32 format holds in one file, and are not copied: A long set, …")
        inside(ready, "deviceSyncNow")
    }
    function test_the_end_names_what_was_left_out_and_ejects() {
        const files = [{ title: "A song", path: "Music/a", reason: "The copy did not match the original.", detail: "" }, { title: "", path: "Music/b", reason: "Refused.", detail: "" }]
        const status = { phase: "done", busy: false, label: "Sync complete, with files left out", summary: "1 copied", total: 3, completed: 3, progress: 1, progress_text: "3 of 3 files", skipped: files, skipped_count: 5,
            ending: { copied: "3.1 GiB copied", skipped: "5 files were not copied.", next: "Eject the storage before you disconnect it.", can_eject: true } }
        for (const size of [[360, 558], [1000, 758]]) {
            const progress = make(progressComponent, { width: size[0], height: size[1], narrow: size[0] < 500, rows: test.changes, document: { page_count: 1, can_review: true }, status: status })
            compare(findChild(progress, "deviceEndingCopied").text, "3.1 GiB copied")
            compare(findChild(progress, "deviceEndingFiles").count, 2)
            compare(findChild(progress, "deviceEndingMore").text, "and 3 more files")
            compare(findChild(progress, "deviceEndingNext").text, status.ending.next)
            verify(!findChild(progress, "deviceProgressBar").visible, "a finished sync has no bar")
            inside(progress, "deviceEject")
            mouseClick(findChild(progress, "deviceEject"))
            compare(DeviceSync.lastAction, ["eject"])
            progress.busy = true
            progress.status = Object.assign({}, status, { phase: "ejecting", busy: true, ending: Object.assign({}, status.ending, { can_eject: false }) })
            verify(!findChild(progress, "deviceCancel").visible)
            verify(findChild(progress, "deviceEndingNext").visible)
            progress.busy = false
            progress.status = Object.assign({}, status, { ejected: true, ending: Object.assign({}, status.ending, { can_eject: false }) })
            verify(!findChild(progress, "deviceEject").visible)
            verify(!findChild(progress, "deviceSeePlayer").visible, "an ejected storage cannot be read")
        }
    }
    function test_an_interrupted_sync_shows_its_details_and_recovers() {
        const progress = make(progressComponent, { rows: [], document: { page_count: 1, can_review: true }, status: { phase: "error", busy: false, label: "Sync needs attention", total: 131, completed: 62, progress: 0.47, progress_text: "62 of 131 files · 1.6 GiB", current: "Music/Miles Davis/Sketches of Spain/01.flac",
            error: { message: "The player is not responding. Reconnect it and try again.", detail: "transport: mtp\nproblem: timeout", recovery: true } } })
        const notice = findChild(progress, "deviceProgressNotice")
        verify(notice.visible)
        verify(notice.details, "the details are open in Changes")
        verify(!findChild(progress, "deviceChangeList").visible)
        verify(!findChild(progress, "deviceReviewAgain").visible)
        mouseClick(findChild(progress, "deviceRecover"))
        compare(DeviceSync.lastAction, ["preview", true])
        progress.status = { phase: "cancelled", busy: false, label: "Sync cancelled", total: 10, completed: 4, progress: 0.4, progress_text: "4 of 10 files · 20 MiB", error: { message: "Device sync was cancelled. Its progress is saved for recovery.", detail: "", recovery: false } }
        verify(findChild(progress, "deviceReviewAgain").visible)
        verify(!findChild(progress, "deviceRecover").visible)
    }
    function test_a_running_sync_keeps_its_list_and_cancel_on_a_short_screen() {
        for (const size of [[360, 558], [1000, 758]]) {
            const progress = make(progressComponent, { width: size[0], height: size[1], narrow: size[0] < 500, busy: true, rows: test.changes, document: { page_count: 1, can_review: true }, status: { phase: "transferring", busy: true, label: "Syncing music…", total: 131, completed: 46, progress: 0.35, progress_text: "46 of 131 files · 1.2 GiB", current: "Locomotion" } })
            const list = inside(progress, "deviceChangeList")
            verify(list.height >= DeviceLayout.stackedLineHeight * 2, "the list shows two rows at " + size + ": " + list.height)
            inside(progress, "deviceCancel")
            const foot = findChild(progress, "deviceCancel").mapToItem(progress, 0, 0).y
            verify(list.mapToItem(progress, 0, list.height).y <= foot, "the footer does not cover the list at " + size)
        }
    }
    function test_empty_huge_and_unknown_progress_stays_inside_the_box() {
        const long = "Very long ".repeat(60)
        const progress = make(progressComponent, { width: 360, height: 558, narrow: true, busy: true, rows: [], document: {}, status: { phase: "transferring", busy: true, label: long, total: 5, completed: 99, progress: 7, progress_text: long, current: long } })
        verify(findChild(progress, "deviceProgressTitle").width <= progress.width)
        verify(findChild(progress, "deviceProgressBar").fill <= findChild(progress, "deviceProgressBar").width, "an overshooting progress is clamped")
        inside(progress, "deviceCancel")
        progress.status = { phase: "done", label: "Sync complete", total: 0, progress: -3, covers: -2 }
        progress.busy = false
        verify(!findChild(progress, "deviceProgressBar").visible)
        verify(!findChild(progress, "deviceProgressCovers").visible)
        verify(!findChild(progress, "deviceReviewAgain").enabled, "no review without can_review")
        progress.status = {}
        compare(findChild(progress, "deviceProgressTitle").text, "")
    }

    function test_before_a_review_the_files_chosen_in_device_wait_and_can_stay() {
        const pane = make(changesPaneComponent, { status: { phase: "idle" }, document: { can_review: true }, device: test.stagedDevice })
        compare(pane.mode, "before")
        verify(findChild(pane, "deviceBeforeReview").visible)
        compare(findChild(pane, "deviceStagedCount").text, "2 files wait to be removed · 158 MiB")
        const list = findChild(pane, "deviceStagedList")
        tryCompare(list, "count", 2)
        tryVerify(() => list.itemAtIndex(0) !== null)
        mouseClick(findChild(list.itemAtIndex(0), "deviceUnstage"))
        compare(DeviceSync.lastAction, ["unstageDeviceRemoval", "Old/fratres.mp3", true])
        mouseClick(findChild(pane, "deviceClearStaged"))
        compare(DeviceSync.lastAction, ["clearStagedRemovals"])
        mouseClick(findChild(pane, "devicePreview"))
        compare(DeviceSync.lastAction, ["preview", false])
        pane.document = { can_review: false }
        verify(!findChild(pane, "devicePreview").enabled)
        pane.device = { staged_count: 0, staged: [] }
        verify(!findChild(pane, "deviceStagedList").visible)
    }
    // A ready, failed or cancelled review never traps the removals chosen in Device.
    function test_a_review_gives_back_the_staged_removals() {
        const ready = make(readyComponent, { rows: test.changes, document: { page_count: 1 }, status: test.reviewed, device: { staged_count: 0, staged: [] } })
        const change = findChild(ready, "deviceChangeRemovals")
        verify(change && !change.visible, "nothing staged, nothing to change")
        ready.device = test.stagedDevice
        verify(change.visible)
        compare(change.Accessible.role, Accessible.Button)
        compare(change.Accessible.name, "Change removals")
        ready.busy = true
        verify(!change.enabled, "a task that runs keeps its review")
        ready.busy = false
        wait(20)
        mouseClick(change)
        compare(DeviceSync.lastAction, ["discardReview"])
        const progress = make(progressComponent, { rows: [], document: { page_count: 1, can_review: true }, device: test.stagedDevice, status: { phase: "cancelled", busy: false, label: "Operation cancelled" } })
        const again = findChild(progress, "deviceChangeRemovals")
        verify(again && again.visible, "a cancelled review")
        progress.status = { phase: "error", busy: false, label: "Operation stopped with errors", error: { message: "The device review needs attention before continuing.", detail: "Old/fratres.mp3 changed after it was listed", recovery: false } }
        verify(again.visible, "a failed review")
        DeviceSync.lastAction = []
        again.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["discardReview"])
        DeviceSync.lastAction = []
        again.Accessible.pressAction()
        compare(DeviceSync.lastAction, ["discardReview"])
        progress.status = Object.assign({}, progress.status, { error: { message: "The player is not responding.", detail: "", recovery: true } })
        verify(!again.visible, "an interrupted sync is recovered first")
        progress.status = { phase: "done", busy: false, label: "Sync complete" }
        verify(!again.visible, "a sync that landed has nothing staged to change")
        progress.status = { phase: "cancelled", busy: false }
        progress.device = { staged_count: 0, staged: [] }
        verify(!again.visible)
        progress.device = test.stagedDevice
        progress.busy = true
        verify(!again.visible, "a task that runs keeps its list")
    }
    function test_changing_removals_goes_back_to_the_staged_list() {
        const pane = make(changesPaneComponent, { rows: test.changes, document: { page_count: 1, can_review: true }, device: test.stagedDevice, status: test.reviewed })
        tryVerify(() => findChild(pane, "deviceChangeRemovals") !== null && findChild(pane, "deviceChangeRemovals").visible)
        wait(20)
        mouseClick(findChild(pane, "deviceChangeRemovals"))
        compare(DeviceSync.lastAction, ["discardReview"])
        // As the facade publishes a discarded review.
        pane.status = { phase: "idle", plan: "" }
        compare(pane.mode, "before")
        tryVerify(() => findChild(pane, "deviceStagedList") !== null)
        tryCompare(findChild(pane, "deviceStagedList"), "count", 2)
        verify(findChild(pane, "deviceClearStaged").enabled)
    }
    function test_the_staged_list_works_from_the_keyboard() {
        const before = make(beforeComponent, { document: { can_review: true }, device: test.stagedDevice })
        const list = findChild(before, "deviceStagedList")
        tryVerify(() => list.itemAtIndex(1) !== null)
        verify(list.activeFocusOnTab)
        compare(list.itemAtIndex(1).Accessible.role, Accessible.ListItem)
        verify(list.itemAtIndex(1).Accessible.name.includes("Part I"))
        verify(list.itemAtIndex(1).Accessible.name.includes("Other Chilpa"))
        list.forceActiveFocus()
        keyClick(Qt.Key_Down)
        compare(list.currentIndex, 1)
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["unstageDeviceRemoval", "Music/x.flac", false])
        DeviceSync.lastAction = []
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, ["unstageDeviceRemoval", "Music/x.flac", false])
        DeviceSync.lastAction = []
        // Delete and Backspace would read as removing the file: they do nothing here.
        keyClick(Qt.Key_Delete)
        keyClick(Qt.Key_Backspace)
        compare(DeviceSync.lastAction, [])
        list.itemAtIndex(0).Accessible.pressAction()
        compare(DeviceSync.lastAction, ["unstageDeviceRemoval", "Old/fratres.mp3", true])
    }
    function test_a_busy_before_does_nothing_and_odd_counts_stay_inside() {
        const before = make(beforeComponent, { busy: true, document: { can_review: true }, device: test.stagedDevice })
        const list = findChild(before, "deviceStagedList")
        tryVerify(() => list.itemAtIndex(0) !== null)
        verify(!findChild(before, "devicePreview").enabled)
        verify(!findChild(before, "deviceClearStaged").enabled)
        verify(!list.activeFocusOnTab)
        list.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, [])
        before.busy = false
        before.device = { staged_count: -5, staged: [] }
        compare(before.stagedCount, 0)
        verify(!list.visible)
        // A listing cut by its budget says how many are not drawn.
        before.device = { staged_count: 900000, staged: test.stagedDevice.staged, staged_bytes: "1 TiB" }
        verify(findChild(before, "deviceStagedMore").visible)
        compare(findChild(before, "deviceStagedMore").text, "and 899998 more files")
        verify(list.height >= 0)
        verify(list.y + list.height <= findChild(before, "devicePreview").mapToItem(before, 0, 0).y)
    }
    function test_the_staged_list_keeps_a_height_on_a_phone() {
        const before = make(beforeComponent, { width: 360, height: 558, document: { can_review: true }, device: test.stagedDevice })
        const list = findChild(before, "deviceStagedList")
        tryVerify(() => list.itemAtIndex(1) !== null)
        verify(list.height >= DeviceLayout.lineHeight)
        verify(!findChild(list.itemAtIndex(0), "deviceStagedOrigin").visible)
        verify(list.itemAtIndex(0).width <= before.width)
    }
    function test_each_phase_has_its_state() {
        const pane = make(changesPaneComponent, { status: { phase: "idle" }, document: {}, device: {} })
        const expected = [["idle", "before"], ["reading", "before"], ["preparing", "reviewing"], ["downloading", "reviewing"], ["review", "ready"], ["transferring", "progress"], ["done", "progress"], ["cancelled", "progress"], ["error", "progress"]]
        for (const [phase, mode] of expected) {
            pane.status = { phase: phase }
            compare(pane.mode, mode, phase)
        }
        pane.status = { phase: "cancelling", review_stage: "sources" }
        compare(pane.mode, "reviewing", "cancelling a review stays on the review")
        pane.status = { phase: "cancelling", review_stage: "" }
        compare(pane.mode, "progress", "cancelling a transfer stays on the transfer")
        pane.status = { phase: "review", plan: "p", can_sync: true }
        tryVerify(() => findChild(pane, "deviceSyncNow") !== null)
    }
    // A storage plugged in, a browse or a picture runs over a ready review and puts the status back:
    // the review stays mounted, its approvals with it.
    function test_a_task_that_puts_the_status_back_keeps_a_ready_review_and_its_approvals() {
        const pane = make(changesPaneComponent, { rows: test.changes, document: { page_count: 1, can_review: true }, device: {}, status: test.reviewed })
        tryVerify(() => findChild(pane, "deviceApproveForeign") !== null)
        const foreign = findChild(pane, "deviceApproveForeign")
        wait(20)
        mouseClick(foreign)
        verify(foreign.checked)
        for (const phase of ["reconnecting", "browsing", "picture"]) {
            pane.status = Object.assign({}, test.reviewed, { phase: phase, busy: true, label: "Looking for players…" })
            compare(pane.mode, "ready", phase)
            verify(!findChild(pane, "deviceSyncNow").enabled, phase + ": Sync now waits for the task")
            pane.status = test.reviewed
            verify(findChild(pane, "deviceApproveForeign") === foreign, phase + ": the same review")
            verify(foreign.checked, phase + ": its approval stays")
        }
        pane.status = Object.assign({}, test.reviewed, { phase: "reconnecting", busy: true, plan: "" })
        compare(pane.mode, "before", "a task without a review shows the staged list")
    }
    function test_a_sync_the_status_says_runs_shows_cancel_whatever_busy_the_owner_passes() {
        const pane = make(changesPaneComponent, { busy: false, rows: test.changes, document: { page_count: 1, can_review: true }, device: {},
            status: { phase: "transferring", busy: true, label: "Syncing music…", total: 10, completed: 4, progress: 0.4, progress_text: "4 of 10 files" } })
        tryVerify(() => findChild(pane, "deviceCancel") !== null)
        verify(findChild(pane, "deviceCancel").visible, "Cancel shows while the status runs")
        verify(!findChild(pane, "deviceReviewAgain").visible, "no new review while one runs")
        verify(!findChild(pane, "deviceSeePlayer").visible)
        verify(findChild(pane, "deviceProgressLeave").visible)
        pane.status = test.reviewed
        pane.status = Object.assign({}, test.reviewed, { busy: true })
        tryVerify(() => findChild(pane, "deviceSyncNow") !== null)
        verify(!findChild(pane, "deviceSyncNow").enabled, "Sync now waits for the task that runs")
        pane.status = { phase: "idle", busy: true }
        tryVerify(() => findChild(pane, "devicePreview") !== null)
        verify(!findChild(pane, "devicePreview").enabled, "Review changes waits for the task that runs")
    }
    function test_a_held_player_in_a_failed_sync_can_be_released_from_the_pane() {
        const pane = make(changesPaneComponent, { status: { phase: "error", label: "Sync needs attention", error: { message: "The player is busy.", detail: "", release: true, recovery: false } }, document: {}, device: {} })
        tryVerify(() => findChild(pane, "deviceReleasePlayer") !== null && findChild(pane, "deviceReleasePlayer").visible)
        const release = findChild(pane, "deviceReleasePlayer")
        wait(50)
        mouseClick(release)
        compare(DeviceSync.lastAction, ["release"])
        pane.status = { phase: "transferring", busy: true, total: 3, completed: 1, progress: 0.3, label: "Syncing" }
        pane.busy = true
        tryVerify(() => findChild(pane, "deviceCancel") !== null && findChild(pane, "deviceCancel").visible)
        pane.status = { phase: "preparing", busy: true, review_stage: "registry", review_stage_label: "Reading", total: 4, completed: 1 }
        pane.status = { phase: "idle" }
        pane.status = { phase: "preparing", busy: true, review_stage: "sources", review_stage_label: "Sources", total: 4, completed: 1 }
        tryVerify(() => findChild(pane, "deviceReviewStep_0") !== null)
        verify(findChild(pane, "deviceReviewStep_1") === null, "a new review starts with no stages")
    }
}
