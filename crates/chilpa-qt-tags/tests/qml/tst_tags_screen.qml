import QtQuick
import QtTest
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"
import "../../qml/Theme"

// The tags page in its four faces: with tags or without, with Moods or
// without; the cloud and its pick, the lists, and what can be answered to
// each idea.
TestCase {
    id: suite
    name: "TagsScreen"
    when: windowShown
    visible: true
    width: 1200
    height: 900

    Component { id: screenOf; TagsScreen { width: 1200; height: 900 } }

    readonly property var melancholic: ({ key: "mood.sad", label: "Melancholic", tag: false, reason: "mood", count: 1186, covers: [] })
    readonly property var road: ({ key: "similar:2", label: "Para manejar", tag: true, reason: "similar", count: 18, covers: [] })
    readonly property var night: ({ key: "copy:1", label: "Nocturna", tag: true, reason: "copy", count: 6, covers: [] })
    readonly property var records: [{ id: 5, title: "Jar of Songs", artist: "Band", covers: [] }, { id: 6, title: "Shadows", artist: "Others", covers: [] }]
    property var tags_: Tags.all_
    property var lists_: Tags.lists_

    function initTestCase() { tags_ = Tags.all_; lists_ = Tags.lists_ }
    function init() {
        Tags.asked.length = 0
        Tags.all_ = tags_
        Tags.lists_ = lists_
        Tags.moods = false
        Tags.slow = false
        face([], false)
        SettingsModel.preferences = ({})
        Navigation.went = []
        Navigation.page = ""
    }
    // The ideas the page has.
    function face(sections, mention) { Tags.ideas_ = { tags: Tags.all_.length > 0, moods: Tags.moods, sections: sections, mention: mention } }
    function opened(size) {
        const page = createTemporaryObject(screenOf, suite, size || {})
        tryVerify(() => page.found !== null || Tags.slow)
        waitForPolish(page.Window.window)
        return page
    }
    function shown(page, name) { const item = findChild(page, name); return item !== null && item.visible }
    function asked(what) { return Tags.asked.filter(call => call === what).length }
    function named(count) { return Number(count).toLocaleString(Qt.locale(), "f", 0) }

    // The four faces.

    function test_with_tags_and_moods_it_has_the_cloud_the_lists_and_the_ideas() {
        Tags.moods = true
        face([{ kind: "ready", ideas: [melancholic, road] }], false)
        const page = opened()
        for (const part of ["tagsCloud", "tagsLists", "tagsReady", "tagsFind", "tagsNewList"]) verify(shown(page, part), part)
        for (const part of ["tagsFresh", "tagsCopies", "tagsMoods", "tagsHeard", "tagsMention", "tagsAnywhere"]) verify(!shown(page, part), part)
        const first = findChild(page, "idea:mood.sad"), second = findChild(page, "idea:similar:2")
        compare(findChild(first, "ideaTitle").text, "Melancholic")
        compare(findChild(first, "ideaDetail").text, "1186 tracks from Moods")
        compare(findChild(first, "ideaTake").text, "Keep as tag")
        compare(findChild(second, "ideaTitle").text, "More for Para manejar")
        compare(findChild(second, "ideaDetail").text, "18 tracks that sound like it")
        compare(findChild(second, "ideaTake").text, "Add " + named(18))
        verify(findChild(page, "tagsReady").x > findChild(page, "tagsLists").width, "they are beside the lists")
    }

    function test_with_tags_and_without_moods_it_has_the_copies_and_one_line() {
        face([{ kind: "copies", ideas: [night] }], true)
        const page = opened()
        for (const part of ["tagsCloud", "tagsLists", "tagsCopies", "tagsMention"]) verify(shown(page, part), part)
        for (const part of ["tagsFresh", "tagsReady", "tagsMoods", "tagsHeard", "tagsAnywhere"]) verify(!shown(page, part), part)
        compare(findChild(findChild(page, "idea:copy:1"), "ideaDetail").text, "6 tracks you tagged on another album")
        compare(findChild(page, "tagsLists").width, page.width - Metrics.contentX * 2, "the lists have the whole page")
    }

    function test_without_tags_and_with_moods_it_begins_with_them() {
        Tags.all_ = []; Tags.lists_ = []; Tags.moods = true
        face([{ kind: "moods", ideas: [melancholic] }, { kind: "heard", first: false, albums: records }], false)
        const page = opened()
        for (const part of ["tagsFresh", "tagsMoods", "tagsHeard"]) verify(shown(page, part), part)
        for (const part of ["tagsCloud", "tagsViewAll", "tagsLists", "tagsFind", "tagsNewList", "tagsAnywhere", "tagsMention"]) verify(!shown(page, part), part)
        verify(findChild(page, "tagsMoods").y < findChild(page, "tagsHeard").y)
        mouseClick(findChild(findChild(page, "idea:mood.sad"), "ideaCard"))
        compare(asked("playIdea:mood.sad"), 1, "it plays before it is anything")
    }

    function test_without_tags_or_moods_it_begins_with_what_was_heard() {
        Tags.all_ = []; Tags.lists_ = []
        face([{ kind: "heard", first: true, albums: records }], true)
        const page = opened()
        for (const part of ["tagsFresh", "tagsHeard", "tagsAnywhere", "tagsMention"]) verify(shown(page, part), part)
        for (const part of ["tagsCloud", "tagsLists", "tagsMoods", "tagsCopies", "tagsReady"]) verify(!shown(page, part), part)
        let edited = []
        const watch = (kind, ids, focus) => { edited = [kind, ids, focus] }
        Tags.editRequested.connect(watch)
        mouseClick(findChild(findChild(page, "heard5"), "heardTag"))
        Tags.editRequested.disconnect(watch)
        compare(edited, ["album", "[5]", true])
    }

    function test_with_nothing_heard_it_says_where_tags_are_made() {
        Tags.all_ = []; Tags.lists_ = []
        const page = opened()
        for (const part of ["tagsFresh", "tagsAnywhere"]) verify(shown(page, part), part)
        for (const part of ["tagsHeard", "tagsMention"]) verify(!shown(page, part), part)
    }

    // The visit.

    function test_the_cloud_does_not_wait_for_the_ideas() {
        Tags.slow = true
        Tags.moods = true
        const page = opened()
        tryVerify(() => shown(page, "tagsCloud"))
        const lists = findChild(page, "tagsLists"), wide = lists.width
        verify(!shown(page, "tagsReady"))
        Tags.ideasArrived(page.visit - 1, JSON.stringify({ sections: [{ kind: "ready", ideas: [road] }], mention: false }))
        verify(!shown(page, "tagsReady"), "those are of another visit")
        Tags.ideasArrived(page.visit, JSON.stringify({ sections: [{ kind: "ready", ideas: [road] }], mention: false }))
        verify(shown(page, "tagsReady"))
        waitForPolish(page.Window.window)
        compare(lists.width, wide, "what was there does not move")
    }

    function test_an_open_page_is_not_read_again_when_the_library_changes() {
        const page = opened()
        Tags.asked.length = 0
        Library.contentRev++
        wait(20)
        compare(Tags.asked, [])
        Tags.rev++
        compare(asked("read:[]"), 1, "but it is when a tag does")
        compare(asked("ideas"), 0)
    }

    function test_what_another_visit_answers_is_dropped() {
        const page = opened()
        Tags.arrived(page.visit + 1, JSON.stringify({ tags: [], picked: [], count: 0, length: "", lists: [], moods: false }))
        verify(shown(page, "tagsCloud"))
    }

    // Answering.

    function test_an_idea_is_answered_where_it_is_and_taken_back() {
        Tags.moods = true
        face([{ kind: "ready", ideas: [road] }], false)
        const page = opened()
        const row = findChild(page, "idea:similar:2"), take = findChild(row, "ideaTake")
        mouseClick(take)
        compare(asked("take:similar:2"), 1)
        verify(!take.enabled, "once")
        Tags.answered(page.visit, JSON.stringify({ key: "similar:2", state: "taken", count: 17 }))
        verify(!take.visible)
        compare(findChild(row, "ideaSaid").text, "Added 17 tracks", "the ones that had none")
        waitForPolish(page.Window.window)
        mouseClick(findChild(row, "ideaUndo"))
        compare(asked("undo:similar:2"), 1)
        Tags.answered(page.visit, JSON.stringify({ key: "similar:2", state: "offered", count: 0 }))
        verify(take.visible && take.enabled)
        waitForPolish(page.Window.window)
        mouseClick(findChild(row, "ideaDismiss"))
        compare(asked("dismiss:similar:2"), 1)
        Tags.answered(page.visit, JSON.stringify({ key: "similar:2", state: "refused", count: 18 }))
        verify(findChild(row, "ideaUndo").visible)
    }

    function test_a_tag_that_is_gone_says_so_and_offers_nothing() {
        face([{ kind: "copies", ideas: [night] }], false)
        const page = opened()
        const row = findChild(page, "idea:copy:1")
        mouseClick(findChild(row, "ideaTake"))
        Tags.answered(page.visit, JSON.stringify({ key: "copy:1", state: "gone", count: 0 }))
        compare(findChild(row, "ideaSaid").text, "That tag is gone.")
        verify(!findChild(row, "ideaTake").visible && !findChild(row, "ideaUndo").visible)
    }

    function test_an_answer_that_could_not_be_written_can_be_given_again() {
        face([{ kind: "copies", ideas: [night] }], false)
        const page = opened()
        const row = findChild(page, "idea:copy:1")
        mouseClick(findChild(row, "ideaTake"))
        Tags.answered(page.visit, JSON.stringify({ key: "copy:1", error: "the disk is full", state: "offered", count: 0 }))
        verify(findChild(row, "ideaTake").enabled)
        compare(findChild(page, "tagsNote").text, "That change couldn't be saved.")
    }

    // Who has just kept a mood finds Undo where Keep was.
    function test_the_first_tag_does_not_move_what_was_pressed() {
        Tags.all_ = []; Tags.lists_ = []; Tags.moods = true
        face([{ kind: "moods", ideas: [melancholic] }], false)
        const page = opened()
        const item = findChild(page, "idea:mood.sad"), take = findChild(item, "ideaTake")
        const before = take.mapToItem(page, 0, 0), height = page.contentHeight
        mouseClick(take)
        Tags.all_ = tags_
        Tags.answered(page.visit, JSON.stringify({ key: "mood.sad", state: "taken", count: 186 }))
        Tags.rev++
        waitForPolish(page.Window.window)
        compare(findChild(item, "ideaSaid").mapToItem(page, 0, 0).x, before.x)
        verify(shown(page, "tagsFresh") && !shown(page, "tagsCloud"))
        compare(page.contentHeight, height, "what is under it stays where it is")
        Tags.rev++
        verify(!shown(page, "tagsFresh") && shown(page, "tagsCloud"), "a tag from the editor brings the cloud")
    }

    function test_the_moods_line_can_be_sent_away_for_good() {
        face([], true)
        const page = opened()
        mouseClick(findChild(page, "moodsSee"))
        compare(Navigation.went, ["settings", "moods"])
        mouseClick(findChild(page, "moodsNever"))
        verify(!shown(page, "tagsMention"))
        compare(SettingsModel.kept("ui.tags.mentionMoods"), "false")
    }

    // The keyboard and the room.

    function test_everything_is_reached_with_tab_and_pressed_with_the_keys() {
        Tags.moods = true
        face([{ kind: "ready", ideas: [melancholic, road] }], false)
        const page = opened()
        page.forceActiveFocus()
        const stops = []
        for (let at = 0; at < 40; at++) {
            keyClick(Qt.Key_Tab)
            const item = page.Window.activeFocusItem
            if (stops.indexOf(item) >= 0) break
            stops.push(item)
        }
        const reached = name => stops.some(item => { for (let at = item; at; at = at.parent) if (at.objectName === name) return true; return false })
        for (const name of ["tagsFind", "tagsNewList", "tagsMore", "tagsCloud", "tagsViewAll", "occasionCard40", "occasionMore40", "idea:mood.sad", "idea:similar:2"])
            verify(reached(name), name)
        const names = stops.filter(item => item.Accessible.role === Accessible.Button).map(item => item.Accessible.name)
        for (const name of ["Play, Melancholic", "Keep as tag, Melancholic", "Not for me, Melancholic", "Add " + named(18) + ", Para manejar"]) verify(names.indexOf(name) >= 0, name + " in " + names.join(" | "))
    }

    function test_the_keys_answer_an_idea_and_stay_on_it() {
        face([{ kind: "copies", ideas: [night] }], false)
        const page = opened()
        const row = findChild(page, "idea:copy:1")
        findChild(row, "ideaTake").forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Space)
        compare(asked("take:copy:1"), 1)
        Tags.answered(page.visit, JSON.stringify({ key: "copy:1", state: "taken", count: 6 }))
        tryVerify(() => findChild(row, "ideaUndo").activeFocus, 1000, "Undo has the keyboard")
        keyClick(Qt.Key_Return)
        compare(asked("undo:copy:1"), 1)
        Tags.answered(page.visit, JSON.stringify({ key: "copy:1", state: "offered", count: 0 }))
        tryVerify(() => findChild(row, "ideaTake").activeFocus)
    }

    function test_the_arrows_walk_the_cloud() {
        const page = opened()
        const cloud = findChild(page, "tagsCloud")
        cloud.forceActiveFocus()
        verify(findChild(findChild(page, "tagWord" + cloud.marked), "tagWordRing").visible)
        cloud.marked = 1
        keyClick(Qt.Key_Right)
        compare(cloud.marked, 2)
        keyClick(Qt.Key_Space)
        compare(page.picked, [2])
        keyClick(Qt.Key_Left)
        compare(cloud.marked, 1)
    }

    function test_nothing_goes_past_the_edge_data() {
        return [{ tag: "360", width: 360 }, { tag: "768", width: 768 }, { tag: "1200", width: 1200 }]
    }
    function test_nothing_goes_past_the_edge(row) {
        const many = Array.from({ length: 5 }, (_, at) => Object.assign({}, melancholic, { key: "mood." + at, label: "Something quite long to be called" }))
        const faces = [
            [true, [{ kind: "ready", ideas: [melancholic, Object.assign({}, road, { label: "A name that goes on and on and on" })] }]],
            [true, [{ kind: "copies", ideas: [night, Object.assign({}, night, { key: "copy:2" })] }]],
            [false, [{ kind: "moods", ideas: many }, { kind: "heard", first: false, albums: records }]]
        ]
        for (const [tagged, sections] of faces) {
            Tags.all_ = tagged ? tags_ : []
            Tags.lists_ = tagged ? lists_ : []
            Tags.moods = true
            face(sections, true)
            const page = opened({ width: row.width })
            if (tagged) page.toggle(1)
            wait(50)
            const past = []
            const look = item => {
                if (!item.visible || item.opacity === 0) return
                const left = item.mapToItem(page, 0, 0).x
                if (item.width > 0 && (left < -1 || left + item.width > row.width + 1)) past.push((item.objectName || String(item)) + " " + left + " + " + item.width)
                for (const child of item.children) look(child)
            }
            look(page)
            compare(past, [])
            page.destroy()
            wait(1)
        }
    }

    // The cloud and the pick, as before.

    function test_the_cloud_shows_its_words_and_counts_what_does_not_fit() {
        const page = opened()
        compare(findChild(page, "tagWord2").text, "Para manejar")
        verify(findChild(page, "tagsViewAll").text.indexOf("1") >= 0, "it says one is not shown")
        verify(!findChild(page, "tagsPick").visible, "nothing picked, no pick bar")
    }

    function test_a_pick_narrows_the_cloud_and_can_be_played() {
        const page = opened()
        mouseClick(findChild(page, "tagWord1"))
        compare(page.picked, [1])
        compare(asked("read:[1]"), 1)
        wait(50)
        const bar = findChild(page, "tagsPick")
        verify(bar.visible)
        compare(findChild(bar, "tagPickNames").text, "Nocturna")
        mouseClick(findChild(bar, "tagPickPlay"))
        verify(Tags.asked.indexOf("play:[1]:false") >= 0)
    }

    function test_show_in_library_asks_for_the_tag_as_it_is_kept() {
        const page = opened()
        page.toggle(2)
        wait(50)
        mouseClick(findChild(page, "tagPickLibrary"))
        compare(Library.queryText, "tag:\"Para manejar\"")
        compare(Navigation.page, "library")
    }

    function test_view_all_lists_every_tag() {
        const page = opened()
        mouseClick(findChild(page, "tagsViewAll"))
        compare(page.mode, "all")
        verify(findChild(page, "tagsAll").visible)
        verify(findChild(page, "tagBar3") !== null, "a mood word is in its column")
        wait(50)
        mouseClick(findChild(page, "tagsBackToCloud"))
        compare(page.mode, "cloud")
    }

    function test_an_occasion_list_is_made_from_the_pick() {
        const page = opened()
        page.toggle(1)
        wait(50)
        mouseClick(findChild(page, "tagPickSave"))
        const builder = findChild(page, "occasionBuilder")
        tryVerify(() => builder.opened)
        compare(builder.allOf, [1])
        builder.name = "Night"
        mouseClick(findChild(builder, "occasionSave"))
        const saved = Tags.asked.filter(a => a.indexOf("save:") === 0)
        compare(saved.length, 1)
        compare(JSON.parse(saved[0].slice(5)).all_of, [1])
        compare(JSON.parse(saved[0].slice(5)).name, "Night")
    }

    function test_a_list_opens_plays_and_is_changed_from_its_menu() {
        const page = opened()
        const card = findChild(page, "occasionCard40")
        card.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare([Navigation.page, Navigation.selectedId], ["playlist", 40])
        const more = findChild(card, "occasionMore40")
        more.forceActiveFocus()
        keyClick(Qt.Key_Space)
        const menu = findChild(card, "occasionMenu")
        tryVerify(() => menu.opened)
        menu.chosen(0)
        tryVerify(() => findChild(page, "occasionBuilder").opened)
    }
}
