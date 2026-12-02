import QtQuick
import QtQuick.Controls.Basic as Controls
import QtTest
import app.chilpa.devices
import app.chilpa.kit
import "../../qml/Patterns"
import "../../qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

TestCase {
    id: test
    name: "DevicePlayer"
    when: windowShown
    visible: true
    width: 1280
    height: 900
    property var pane: null
    Component { id: spyComponent; SignalSpy {} }
    Component { id: paneComponent; DevicePane { backend: DeviceSync; width: 1100; height: 760 } }
    // A facade that stages synchronously, as the bridge publishes: it grows the list in Changes,
    // or refuses with the error the bridge would put in the status.
    Component {
        id: stagingComponent
        QtObject {
            property var pane: null
            property bool refuse: false
            property int asked: 0
            function stageDeviceRemovals() {
                asked++
                if (refuse) pane.status = Object.assign({}, pane.status, { error: { message: "Choose at most 50,000 files to remove at once.", detail: "", recovery: false } })
                else pane.device = Object.assign({}, pane.device, { staged_count: (pane.device.staged_count || 0) + (pane.device.unstaged_count || 0), unstaged_count: 0 })
            }
        }
    }
    readonly property var space: ({ capacity: 1000, available: 400, "this": 300, other: 200, foreign: 100, complete: true, available_text: "400 B", this_text: "300 B", other_text: "200 B", foreign_text: "100 B", labels: { "this": "This Chilpa", other: "Other Chilpa", foreign: "Not from Chilpa", free: "Free" } })
    readonly property var catalog: ({ can_review: true, profile_folder: "Chilpa", device_picture: "", device_picture_version: 0, device_picture_error: null, storage_notice: "",
        profiles: [{ id: "p", name: "M21 microSD", connected: true, detail: "FiiO M21 · SanDisk microSD", folder: "Chilpa", kind: "player" }],
        destinations: [{ id: "usb/1", name: "FiiO M21 · SanDisk microSD", player: "FiiO M21", storage: "SanDisk microSD", capacity: "238.5 GiB", available: "57.0 GiB", detail: "", writable: true, kind: "player", profile: "p" }] })
    readonly property var held: ({ profile: "p", destination: "", phase: "idle", error: { message: "KDE's MTP service (used by Dolphin) is holding FiiO M21.", detail: "Releasing it closes kiod6.", recovery: false, release: { holder: { kind: "kde" }, node: "/dev/bus/usb/003/025" } } })
    function rows(count) {
        const made = []
        for (let at = 0; at < count; at++) {
            const origin = ["this", "other", "foreign"][at % 3]
            made.push({ id: "album:" + at, kind: "album", title: "Album " + at, detail: "Artist · 4 tracks", origin: origin,
                origin_label: { "this": "This Chilpa", other: "Other Chilpa · mini", foreign: "Not from Chilpa" }[origin],
                origin_tag: { "this": "", other: "From other Chilpa instance", foreign: "Not from Chilpa" }[origin],
                cover: at === 2 ? "none" : "embedded", art: "", size: "100 MiB", size_bytes: 104857600, checked: false, stageable: origin !== "this", duplicate: false, open: true, path: "" })
        }
        return made
    }
    function loaded(extra) {
        return Object.assign({ loaded: true, loading: false, error: null, kind: "player", view: "albums", origin: "all", query: "", page: 0, pages: 2, total: 412, location: "", can_back: false, complete: true,
            rows: rows(30), space: test.space, checked_count: 0, checked_bytes: "0 B", unstaged_count: 0, staged_count: 0, staged_bytes: "0 B", staged: [], bytes: 1000, bytes_text: "146.2 GiB", no_cover: 2 }, extra || {})
    }
    function init() {
        ThemeModel.palette = {"surface.window":"#1b1e20","surface.panel":"#232629","text.primary":"#fcfcfc","text.secondary":"#a1a9b1","text.tertiary":"#6e767e","stroke.hairline":"#34373a","fill.field":"#2b2e30","state.selected":"#34373a","state.stripe":"#212426","row.selected":"#3d2225","accent":"#d8323a","text.onAccent":"#ffffff","status.negative":"#e5606d","status.positive":"#27ae60"}
        ThemeModel.rev++
        DeviceSync.lastAction = []
        pane = createTemporaryObject(paneComponent, test, { document: test.catalog, status: { profile: "p", destination: "usb/1", phase: "idle", label: "Choose music for this storage" }, device: loaded(), music: ({}) })
        verify(pane)
        wait(20)
    }
    function child(name) { const item = findChild(pane, name); verify(item !== null, name); return item }
    // Positioners place what a property change showed on the next frame; a click waits for it.
    function settled() { wait(20) }
    function click(name) { settled(); const item = child(name); verify(item.visible, name); mouseClick(item, item.width / 2, item.height / 2) }
    function spy(target, signalName) { return createTemporaryObject(spyComponent, test, { target: target, signalName: signalName }) }
    // The item lies inside `box`, measured in the box's own coordinates.
    function inside(item, box, what) {
        const at = item.mapToItem(box, 0, 0)
        verify(at.x >= -0.5 && at.x + item.width <= box.width + 0.5, what + " fits across: x " + at.x + " width " + item.width + " in " + box.width)
    }

    function test_a_read_player_lists_its_albums_by_view_origin_search_and_page() {
        const items = child("devicePlayerItems")
        tryCompare(items, "count", 30)
        compare(items.Accessible.role, Accessible.List)
        compare(items.Accessible.name, "412 albums")
        compare(child("devicePlayerCount").text, "412 albums · 146.2 GiB")
        compare(child("devicePlayerNoCover").text, "2 albums have no cover on the player")
        verify(!child("devicePlayerIncomplete").visible)
        click("devicePlayerView_songs")
        compare(DeviceSync.lastAction, ["deviceView", "songs"])
        click("devicePlayerOrigin_foreign")
        compare(DeviceSync.lastAction, ["deviceOrigin", "foreign"])
        child("devicePlayerSearch").text = "Blue"
        compare(DeviceSync.lastAction, ["deviceSearch", "Blue"])
        click("devicePlayerNextPage")
        compare(DeviceSync.lastAction, ["devicePage", 1])
        click("devicePlayerReload")
        compare(DeviceSync.lastAction, ["readDevice"])
        pane.device = loaded({ complete: false })
        verify(child("devicePlayerIncomplete").visible)
    }
    function test_cards_open_albums_and_check_files_from_elsewhere() {
        const items = child("devicePlayerItems")
        tryVerify(() => items.itemAtIndex(1) !== null)
        const card = items.itemAtIndex(1)
        mouseClick(findChild(card, "deviceTileCheck"))
        compare(DeviceSync.lastAction, ["deviceToggle", "album:1"])
        mouseClick(card, card.width / 2, card.width / 2)
        compare(DeviceSync.lastAction, ["deviceOpen", "album:1"])
        verify(!findChild(items.itemAtIndex(0), "deviceTileCheck").visible, "this Chilpa's music leaves from Sync")
        pane.device = loaded({ can_back: true, location: "Artist › Album 1", total: 4, rows: [{ id: "file:9", kind: "song", title: "Track", detail: "Artist · Album 1", origin: "other", origin_label: "Other Chilpa · mini", origin_tag: "From other Chilpa instance", cover: "", art: "", size: "10 MiB", checked: false, stageable: true, open: false }] })
        compare(child("devicePlayerCount").text, "Artist › Album 1 · 4 songs · 146.2 GiB")
        click("devicePlayerBack")
        compare(DeviceSync.lastAction, ["deviceBack"])
    }
    function test_the_list_shows_rows_with_their_check() {
        const layout = spy(pane, "layoutAsked")
        click("devicePlayerList")
        compare(layout.signalArguments[0][0], false)
        pane.grid = false
        tryVerify(() => findChild(pane, "devicePlayerItems") !== null && findChild(pane, "devicePlayerItems").cellWidth === undefined, 5000, "the list replaced the grid")
        const items = child("devicePlayerItems")
        compare(items.Accessible.role, Accessible.List)
        tryVerify(() => items.itemAtIndex(1) !== null)
        verify(findChild(items.itemAtIndex(1), "deviceRowCheck").visible)
        mouseClick(findChild(items.itemAtIndex(1), "deviceRowCheck"))
        compare(DeviceSync.lastAction, ["deviceToggle", "album:1"])
        verify(items.activeFocusOnTab, "the list is one Tab stop")
        verify(!items.itemAtIndex(1).activeFocusOnTab, "its rows are not")
        items.forceActiveFocus()
        compare(items.currentIndex, 1, "a row used with the mouse becomes the current one")
        verify(items.currentItem.activeFocus, "the current row draws the focus ring")
        keyClick(Qt.Key_Up)
        compare(items.currentIndex, 0)
        keyClick(Qt.Key_Up)
        compare(items.currentIndex, 0, "the first row stays first")
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Down)
        compare(items.currentIndex, 2)
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["deviceToggle", "album:2"])
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, ["deviceOpen", "album:2"])
        keyClick(Qt.Key_End)
        compare(items.currentIndex, 29)
        tryVerify(() => items.currentItem.y + items.currentItem.height <= items.contentY + items.height + 0.5 && items.currentItem.y >= items.contentY - 0.5, 5000, "the last row is in sight")
        keyClick(Qt.Key_Home)
        compare(items.currentIndex, 0)
    }
    function test_checked_files_wait_in_changes_until_a_review_is_approved() {
        verify(!child("devicePlayerChecked").visible)
        pane.device = loaded({ checked_count: 3, unstaged_count: 3, checked_bytes: "1.9 GiB" })
        verify(child("devicePlayerChecked").visible)
        compare(child("devicePlayerCheckedCount").text, "3 files checked · 1.9 GiB")
        click("deviceStageRemovals")
        compare(DeviceSync.lastAction, ["stageDeviceRemovals"])
        click("deviceClearChecks")
        compare(DeviceSync.lastAction, ["clearDeviceChecks"])
    }
    function test_staging_that_took_effect_goes_to_changes() {
        const staging = createTemporaryObject(stagingComponent, test, { pane: pane })
        pane.backend = staging
        pane.device = loaded({ checked_count: 4, unstaged_count: 3, staged_count: 1, checked_bytes: "1.9 GiB" })
        const changes = spy(pane, "changesAsked")
        click("deviceStageRemovals")
        compare(staging.asked, 1)
        compare(changes.count, 1)
        verify(!child("deviceStageError").visible)
    }
    function test_staging_that_fails_stays_on_device_and_says_why_at_the_bar() {
        pane.status = Object.assign({}, pane.status, { error: { message: "An older error.", detail: "", recovery: false } })
        const staging = createTemporaryObject(stagingComponent, test, { pane: pane, refuse: true })
        pane.backend = staging
        pane.device = loaded({ checked_count: 3, unstaged_count: 3, checked_bytes: "1.9 GiB" })
        verify(!child("deviceStageError").visible, "an error from elsewhere does not show at the bar")
        const changes = spy(pane, "changesAsked")
        click("deviceStageRemovals")
        compare(staging.asked, 1)
        compare(changes.count, 0, "a refused staging stays on Device")
        settled()
        const notice = child("deviceStageError"), bar = child("devicePlayerChecked")
        verify(notice.visible)
        compare(notice.error.message, "Choose at most 50,000 files to remove at once.")
        verify(notice.mapToItem(pane, 0, 0).y + notice.height <= bar.mapToItem(pane, 0, 0).y + 0.5, "the reason sits over the bar that was pressed")
        inside(notice, child("devicePlayerView"), "the reason")
        pane.device = loaded({ checked_count: 2, unstaged_count: 2, checked_bytes: "1 GiB" })
        verify(!child("deviceStageError").visible, "changing the checks puts the reason away")
        staging.refuse = false
        click("deviceStageRemovals")
        compare(changes.count, 1, "a staging that takes effect goes on to Changes")
    }
    function test_the_removal_bar_counts_only_checks_not_yet_in_changes() {
        pane.device = loaded({ checked_count: 3, unstaged_count: 0, staged_count: 3, checked_bytes: "1.9 GiB" })
        verify(!child("devicePlayerChecked").visible, "staged files stay checked and wait in Changes")
        pane.device = loaded({ checked_count: 3, unstaged_count: 2, staged_count: 1, checked_bytes: "1.9 GiB" })
        verify(child("devicePlayerChecked").visible)
        compare(child("devicePlayerCheckedCount").text, "2 files checked", "the checked bytes include the staged file, so they are not shown")
        pane.device = loaded({ checked_count: 1, unstaged_count: 1, checked_bytes: "12 MiB" })
        compare(child("devicePlayerCheckedCount").text, "1 file checked · 12 MiB")
    }
    function test_a_held_player_names_its_holder_and_lists_what_this_computer_synced() {
        pane.document = Object.assign({}, test.catalog, { can_review: false })
        pane.status = test.held
        pane.device = { loaded: false, kind: "player", rows: [], staged: [], staged_count: 0 }
        pane.music = { source: "recorded", title: "M21 microSD", recorded: true, view: "music", notice: "Last synced with Chilpa. Files changed elsewhere may differ.", rows: [{ id: "album:0", title: "Record", detail: "Artist · 2 tracks", kind: "album", open: true }], page: 0, pages: 1 }
        const notice = child("deviceHeldNotice")
        verify(notice.visible)
        settled()
        const release = findChild(notice, "deviceReleasePlayer")
        verify(release.visible)
        compare(release.Accessible.name, "Release the player")
        const details = findChild(notice, "deviceNoticeDetails")
        verify(details.visible && details.Accessible.checkable && !details.Accessible.checked)
        details.Accessible.pressAction()
        verify(details.Accessible.checked, "Details says it is open")
        compare(details.Accessible.name, "Hide details")
        mouseClick(release)
        compare(DeviceSync.lastAction, ["release"])
        verify(!child("devicePlayerLoader").active)
        verify(child("deviceRecordedLabel").visible)
        tryCompare(child("deviceMusicList"), "count", 1)
        verify(child("deviceHeroArt").dim)
        verify(!child("deviceReadFirst").visible, "a held player is not offered a read")
    }
    function test_a_missing_storage_says_so_and_offers_the_storages_connected_now() {
        pane.document = Object.assign({}, test.catalog, { can_review: false, storage_notice: "The saved storage is not connected.",
            destinations: test.catalog.destinations.concat([{ id: "volume:car", name: "Car SD · Memory card", player: "Car SD", storage: "Memory card", detail: "", writable: true, kind: "card", profile: "" }]) })
        pane.status = { profile: "p", destination: "", phase: "idle" }
        pane.device = { loaded: false, kind: "player", rows: [], staged: [] }
        compare(child("deviceMissingNotice").text, "The saved storage is not connected.")
        verify(child("deviceMissingNotice").visible)
        const add = spy(pane, "addAsked")
        DeviceSync.lastAction = []
        click("deviceConnectedAction_1")
        compare(DeviceSync.lastAction, [], "the form chooses it; the active storage changes only with Save")
        compare(add.count, 1)
        compare(add.signalArguments[0][0], "volume:car")
        click("deviceConnectedAction_0")
        compare(DeviceSync.lastAction, ["destination", "usb/1"])
    }
    function test_reading_shows_its_progress_can_be_cancelled_and_read_again() {
        pane.device = { loaded: false, loading: true, kind: "player", rows: [], staged: [] }
        pane.status = { profile: "p", destination: "usb/1", phase: "reading", busy: true, label: "Reading the player…" }
        pane.busy = true
        verify(child("deviceReading").visible)
        compare(child("deviceReadingLabel").text, "Reading the player…")
        verify(!child("deviceReadFirst").visible)
        compare(child("deviceReadCancel").Accessible.name, "Cancel")
        click("deviceReadCancel")
        compare(DeviceSync.lastAction, ["cancel"])
        pane.status = { profile: "p", destination: "usb/1", phase: "cancelling", busy: true, label: "Cancelling…" }
        verify(!child("deviceReadCancel").enabled, "a cancel already asked is not asked again")
        pane.busy = false
        pane.status = { profile: "p", destination: "usb/1", phase: "idle" }
        pane.device = { loaded: false, loading: false, kind: "player", rows: [], staged: [], error: { message: "The player stopped answering.", detail: "", recovery: false } }
        verify(child("deviceReadError").visible)
        verify(!child("deviceReading").visible)
        verify(!child("deviceReadFirst").visible, "a failed read says why instead")
        verify(!findChild(child("deviceReadError"), "deviceReleasePlayer").visible)
        compare(child("deviceReadAgain").Accessible.name, "Read the player again")
        click("deviceReadAgain")
        compare(DeviceSync.lastAction, ["readDevice"])
        pane.busy = true
        verify(!child("deviceReadAgain").enabled)
    }
    function test_a_player_not_read_yet_offers_to_read_it() {
        pane.device = { loaded: false, loading: false, kind: "player", rows: [], staged: [] }
        verify(child("deviceNotRead").visible)
        verify(!child("devicePlayerLoader").active)
        compare(child("deviceReadFirst").Accessible.name, "See what is on the player")
        child("deviceReadFirst").forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, ["readDevice"])
        pane.busy = true
        verify(!child("deviceReadFirst").enabled, "another job runs first")
    }
    function test_the_picture_changes_through_the_facade() {
        const art = child("deviceHeroArt")
        art.pictureChosen("/home/me/m21.jpg")
        compare(DeviceSync.lastAction, ["setDevicePicture", "/home/me/m21.jpg"])
        art.genericAsked()
        compare(DeviceSync.lastAction, ["clearDevicePicture"])
    }
    function test_a_refused_picture_says_why_under_the_drawing() {
        verify(!child("devicePictureError").visible)
        pane.document = Object.assign({}, test.catalog, { device_picture_error: { message: "Choose a picture file.", detail: "", recovery: false } })
        settled()
        const notice = child("devicePictureError"), hero = child("deviceHero")
        verify(notice.visible)
        compare(notice.error.message, "Choose a picture file.")
        verify(notice.mapToItem(pane, 0, 0).y >= hero.mapToItem(pane, 0, 0).y + hero.height, "the notice sits under the hero")
        verify(!findChild(notice, "deviceReleasePlayer").visible)
        pane.document = Object.assign({}, pane.document, { can_review: false })
        pane.status = test.held
        verify(child("devicePictureError").visible, "the picture is the profile's, read or not")
        pane.document = Object.assign({}, test.catalog, { device_picture_error: null })
        verify(!child("devicePictureError").visible)
    }
    function test_an_empty_view_says_why() {
        pane.device = loaded({ rows: [], total: 0 })
        verify(child("devicePlayerEmpty").visible)
        compare(child("devicePlayerEmpty").text, "Nothing on the player in this view.")
        pane.device = loaded({ rows: [], total: 0, query: "zzz" })
        compare(child("devicePlayerEmpty").text, "No matching music.")
    }
    function test_files_this_computer_synced_can_never_be_checked() {
        const mine = { id: "album:0", kind: "album", title: "Mine", detail: "", origin: "this", origin_label: "This Chilpa", origin_tag: "", cover: "", art: "", size: "1 MiB", checked: false, stageable: true, open: true, path: "" }
        pane.device = loaded({ rows: [mine], total: 1, pages: 1 })
        let items = child("devicePlayerItems")
        tryVerify(() => items.itemAtIndex(0) !== null && items.itemAtIndex(0).title === "Mine")
        const card = items.itemAtIndex(0)
        verify(!findChild(card, "deviceTileCheck").visible, "a card of this computer's files has no check, whatever the entry says")
        verify(!card.Accessible.checkable)
        card.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["deviceOpen", "album:0"], "Space opens a card that cannot be checked")
        pane.grid = false
        tryVerify(() => findChild(pane, "devicePlayerItems") !== null && findChild(pane, "devicePlayerItems").cellWidth === undefined)
        items = child("devicePlayerItems")
        tryVerify(() => items.itemAtIndex(0) !== null)
        const row = items.itemAtIndex(0)
        verify(!findChild(row, "deviceRowCheck").visible, "nor a row")
        verify(!row.Accessible.checkable)
        DeviceSync.lastAction = []
        row.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["deviceOpen", "album:0"])
    }
    function test_the_keyboard_walks_back_the_cards_the_pages_and_the_removal_bar() {
        pane.device = loaded({ can_back: true, location: "Artist", checked_count: 1, unstaged_count: 1, checked_bytes: "1 MiB" })
        settled()
        const back = child("devicePlayerBack"), items = child("devicePlayerItems")
        compare(back.Accessible.role, Accessible.Button)
        compare(back.Accessible.name, "Back")
        back.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, ["deviceBack"])
        tryVerify(() => items.itemAtIndex(29) !== null)
        verify(!items.itemAtIndex(1).activeFocusOnTab, "cards are not Tab stops")
        keyClick(Qt.Key_Tab)
        verify(items.activeFocus, "Tab from Back reaches the cards")
        compare(items.currentIndex, 0)
        verify(items.currentItem.activeFocus, "the current card draws the focus ring")
        keyClick(Qt.Key_Right)
        compare(items.currentIndex, 1)
        verify(items.currentItem.activeFocus)
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["deviceToggle", "album:1"])
        keyClick(Qt.Key_Return)
        compare(DeviceSync.lastAction, ["deviceOpen", "album:1"])
        keyClick(Qt.Key_Down)
        compare(items.currentIndex, 1 + items.columns)
        keyClick(Qt.Key_Left)
        compare(items.currentIndex, items.columns)
        keyClick(Qt.Key_End)
        compare(items.currentIndex, 29)
        tryVerify(() => items.currentItem.y >= items.contentY - 0.5 && items.currentItem.y + items.currentItem.height <= items.contentY + items.height + 0.5, 5000, "the current card is in sight")
        verify(items.contentY > 0)
        keyClick(Qt.Key_Home)
        compare(items.currentIndex, 0)
        tryCompare(items, "contentY", 0, 5000, "Home brings the first card back in sight")
        const previous = child("devicePlayerPreviousPage"), next = child("devicePlayerNextPage")
        verify(!previous.activeFocusOnTab, "the first page has no previous one")
        keyClick(Qt.Key_Tab)
        verify(next.activeFocus, "one Tab leaves the cards for the pager")
        compare(next.Accessible.name, "Next page")
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["devicePage", 1])
        const stage = child("deviceStageRemovals"), clear = child("deviceClearChecks")
        keyClick(Qt.Key_Tab)
        verify(stage.activeFocus, "Tab goes on to Remove from device")
        compare(stage.Accessible.role, Accessible.Button)
        compare(stage.Accessible.name, "Remove from device")
        keyClick(Qt.Key_Tab)
        verify(clear.activeFocus)
        compare(clear.Accessible.name, "Clear")
        keyClick(Qt.Key_Space)
        compare(DeviceSync.lastAction, ["clearDeviceChecks"])
        keyClick(Qt.Key_Tab, Qt.ShiftModifier)
        keyClick(Qt.Key_Tab, Qt.ShiftModifier)
        keyClick(Qt.Key_Tab, Qt.ShiftModifier)
        verify(items.activeFocus, "Shift+Tab comes back from the pager to the cards in one step")
        keyClick(Qt.Key_Tab, Qt.ShiftModifier)
        verify(back.activeFocus, "and leaves them in one more")
    }
    function test_a_new_view_or_page_starts_on_its_first_entry_once_its_rows_arrive() {
        const items = child("devicePlayerItems")
        tryCompare(items, "count", 30)
        items.forceActiveFocus()
        keyClick(Qt.Key_End)
        compare(items.currentIndex, 29)
        // Rows that share no key with the old ones: the model inserts them, then drops the old.
        const artists = rows(5).map((row, at) => Object.assign({}, row, { id: "artist:" + at, kind: "artist", title: "Artist " + at }))
        pane.device = loaded({ view: "artists", total: 5, rows: artists })
        tryCompare(items, "count", 5)
        settled()
        compare(items.currentIndex, 0, "the first card is current, not the one the old rows pushed last")
        compare(items.currentItem.entry.id, "artist:0")
        keyClick(Qt.Key_End)
        compare(items.currentIndex, 4)
        const next = rows(30).map((row, at) => Object.assign({}, row, { id: "album:p2:" + at }))
        pane.device = loaded({ view: "artists", page: 1, rows: next })
        tryCompare(items, "count", 30)
        settled()
        compare(items.currentIndex, 0, "a new page starts on its first card")
        compare(items.currentItem.entry.id, "album:p2:0")
        verify(items.contentY <= items.originY + 0.5, "and at the top")
    }
    function test_busy_turns_off_what_asks_for_work() {
        pane.device = loaded({ can_back: true, location: "Artist", checked_count: 1, unstaged_count: 1 })
        pane.busy = true
        for (const name of ["devicePlayerBack", "devicePlayerNextPage", "deviceStageRemovals", "deviceClearChecks", "devicePlayerReload", "devicePlayerList", "devicePlayerSearch"])
            verify(!child(name).enabled, name + " waits for the job")
        const items = child("devicePlayerItems")
        tryVerify(() => items.itemAtIndex(1) !== null)
        DeviceSync.lastAction = []
        mouseClick(items.itemAtIndex(1), items.itemAtIndex(1).width / 2, items.itemAtIndex(1).width / 2)
        mouseClick(findChild(items.itemAtIndex(1), "deviceTileCheck"))
        compare(DeviceSync.lastAction, [])
    }
    function test_unknown_and_huge_values_stay_inside_their_box() {
        pane.device = { loaded: true, kind: "player", rows: [], staged: [] }
        compare(child("devicePlayerCount").text, "0 albums")
        verify(child("devicePlayerEmpty").visible)
        for (const name of ["devicePlayerNextPage", "devicePlayerNoCover", "devicePlayerIncomplete", "devicePlayerChecked", "devicePlayerBack"])
            verify(!child(name).visible, name + " says nothing without a value")
        pane.device = loaded({ total: -5, no_cover: -1, unstaged_count: -2, checked_count: -2 })
        compare(child("devicePlayerCount").text, "0 albums · 146.2 GiB", "a count never goes negative")
        verify(!child("devicePlayerNoCover").visible)
        verify(!child("devicePlayerChecked").visible)
        const long = "A folder with a very long name ".repeat(40)
        pane.device = loaded({ location: long, can_back: true, total: 4294967295, no_cover: 4294967295, unstaged_count: 4294967295, checked_count: 4294967295, checked_bytes: "16.0 EiB" })
        settled()
        const view = child("devicePlayerView")
        for (const name of ["devicePlayerCount", "devicePlayerNoCover", "devicePlayerCheckedCount", "deviceStageRemovals", "deviceClearChecks"])
            inside(child(name), view, name)
        compare(child("devicePlayerCheckedCount").text, "2147483647 files checked · 16.0 EiB", "the count given to the translator stays a 32-bit whole number")
        pane.width = 360
        pane.height = 558
        wait(20)
        for (const name of ["devicePlayerCount", "devicePlayerNoCover", "devicePlayerCheckedCount", "deviceStageRemovals", "deviceClearChecks"])
            inside(child(name), view, name + " on a player's screen")
        const head = child("devicePaneHead"), loader = child("devicePlayerLoader")
        verify(head.height <= pane.height)
        verify(loader.height >= 0 && loader.y + loader.height <= pane.height + 0.5, "the list stays in the pane")
        verify(child("devicePlayerItems").height >= 0)
        pane.height = 40
        wait(20)
        verify(head.height >= 0 && loader.height >= 0 && child("devicePlayerItems").height >= 0, "a tiny pane draws nothing negative")
    }
    function test_a_phone_width_keeps_the_list_in_sight_with_the_removal_bar() {
        pane.narrow = true
        pane.width = 360
        pane.height = 558
        pane.device = loaded({ checked_count: 3, unstaged_count: 3, checked_bytes: "1.9 GiB" })
        // A pane of 700 px gives the head's height first; one of 400 px folds, the head riding the list.
        for (const [height, folds] of [[700, false], [400, true]]) {
            pane.height = height
            for (const grid of [true, false]) {
                pane.grid = grid
                tryVerify(() => findChild(pane, "devicePlayerItems") !== null && (findChild(pane, "devicePlayerItems").cellWidth === undefined) === !grid)
                settled()
                const where = height + " px, " + (grid ? "cards" : "rows")
                const view = child("devicePlayerView"), items = child("devicePlayerItems"), head = child("devicePaneHead")
                compare(view.minimumList, grid ? view.cellHeight : DeviceLayout.rowHeight * 2)
                verify(items.height >= view.minimumList, where + " keep their floor: " + items.height)
                verify(child("devicePlayerChecked").visible)
                const stage = child("deviceStageRemovals")
                verify(stage.mapToItem(pane, 0, 0).y + stage.height <= pane.height + 0.5, where + ": the removal bar stays in the pane")
                compare(pane.folded, folds, where)
                if (folds) verify(head.height <= head.contentHeight && head.mapToItem(pane, 0, head.height).y <= stage.mapToItem(pane, 0, 0).y, where + ": folded, the head rides the list and stops over the foot")
                else verify(head.height <= head.contentHeight && head.height + child("devicePlayerLoader").height <= pane.height, where + ": the head gives way first: " + head.height + " of " + head.contentHeight)
                // A head cut by the fold rides the list: its own scrollbar never shows.
                compare(child("devicePaneHeadScrollBar").policy, folds ? Controls.ScrollBar.AlwaysOff : Controls.ScrollBar.AsNeeded, where)
            }
        }
    }
    function test_without_a_list_the_head_takes_the_pane() {
        pane.document = Object.assign({}, test.catalog, { can_review: false, storage_notice: "The saved storage is not connected." })
        pane.status = { profile: "p", destination: "", phase: "idle" }
        pane.device = { loaded: false, kind: "player", rows: [], staged: [] }
        pane.height = 300
        wait(20)
        const head = child("devicePaneHead")
        verify(!child("devicePlayerLoader").active && !child("deviceRecordedLoader").active)
        compare(head.height, Math.min(head.contentHeight, pane.height))
    }
}
