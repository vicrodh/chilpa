import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.sonic
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Screens"

// The page of Moods: each state with its words and its way out, the shelves
// it opened with, and nothing asked while nobody looks.
TestCase {
    id: test
    name: "MoodsScreen"
    when: windowShown
    visible: true
    width: 1280
    height: 900

    Component { id: screenOf; MoodsScreen { width: 1280; height: 900 } }

    function init() { Moods.reset(); Navigation.went = []; Navigation.page = "" }

    function opened(counts, seeds) {
        const page = createTemporaryObject(screenOf, test)
        if (counts) Moods.arrived(page.visit, Moods.cards(counts), JSON.stringify(seeds || []))
        waitForRendering(page)
        return page
    }
    function press(page, name) { const button = findChild(page, name); verify(button, name); mouseClick(button) }

    function test_each_state_says_its_line_and_offers_its_way_out_data() {
        return [
            { tag: "installing", line: { title: "Downloading Moods", share: 0.4, buttons: [{ act: "cancel", text: "Cancel" }] }, bar: true },
            { tag: "preparing", working: true, line: { title: "Getting your music ready…", buttons: [{ act: "pause", text: "Pause" }] }, bar: true },
            { tag: "hearing", working: true, line: { title: "Listening", share: 0.2, buttons: [{ act: "pause", text: "Pause" }] }, bar: true },
            { tag: "away", line: { title: "3 tracks", buttons: [{ act: "pause", text: "Pause" }, { act: "resume", text: "Try again" }] }, bar: false },
            { tag: "paused", line: { title: "Paused.", buttons: [{ act: "resume", text: "Resume" }] }, bar: false },
            { tag: "stopped", line: { title: "Moods stopped.", detail: "why", failed: true, buttons: [{ act: "resume", text: "Try again" }] }, bar: false },
            { tag: "missing", line: { title: "The plugin is off", buttons: [{ act: "ask", text: "Turn it back on" }] }, bar: false }
        ]
    }
    function test_each_state_says_its_line_and_offers_its_way_out(row) {
        Moods.working = row.working === true
        Moods.say(row.tag, row.line)
        const page = opened([30, 0, 0, 0, 0])
        compare(findChild(page, "moodsLineTitle").text, row.line.title)
        compare(findChild(page, "moodsLineDetail").text, row.line.detail || "")
        compare(findChild(page, "moodsLineBar").visible, row.bar)
        for (const button of row.line.buttons) {
            press(page, "moodsAct-" + button.act)
            compare(Moods.asked.pop(), button.act)
            compare(findChild(page, "moodsAct-" + button.act).kind, "secondary", "there is music to play already")
        }
        verify(findChild(page, "moodShelf").visible, "what is ready keeps working")
        verify(!findChild(page, "moodsFirstRun").visible)
    }

    function test_going_on_is_the_main_button_while_there_is_nothing_to_play() {
        Moods.say("paused", { title: "Paused", buttons: [{ act: "resume", text: "Resume" }] })
        const page = opened([0, 0, 0, 0, 0])
        compare(findChild(page, "moodsAct-resume").kind, "primary")
        Moods.say("hearing", { title: "Listening", buttons: [{ act: "pause", text: "Pause" }] })
        compare(findChild(page, "moodsAct-pause").kind, "secondary")
    }

    function test_off_it_says_what_it_is_and_asks_once() {
        Moods.say("off", {}, { on: false })
        const page = opened([0, 0, 0, 0, 0])
        verify(findChild(page, "firstRunText").text.includes("2264"))
        verify(!findChild(page, "moodsLineTitle").visible)
        compare(findChild(page, "emptyMoodDetail").text, "", "nothing is missing yet")
        press(page, "moodsTurnOn")
        compare(Moods.asked.filter(what => what === "ask").length, 1)
    }

    function test_a_library_with_no_files_offers_a_folder_and_no_shelves() {
        Moods.say("empty", { title: "Moods works with music files on this computer." })
        const page = opened([0, 0, 0, 0, 0])
        verify(!findChild(page, "moodShelf").visible)
        press(page, "moodsAddFolder")
        compare(Navigation.page, "libraryFolders")
    }

    function test_the_moods_open_and_play() {
        Moods.say("finished", {})
        const page = opened([31, 0, 22, 0, 0], [{ id: 7, title: "Nutshell", artist: "Band", cover: "" }])
        const sad = findChild(page, "mood-mood.sad").item, like = findChild(page, "like-7")
        compare(sad.detail, "31 tracks")
        verify(findChild(page, "mood-mood.relaxed").item.played === undefined, "nothing to play yet")
        mouseClick(sad, sad.width / 2, 20)
        compare(Navigation.went, ["mood", "mood.sad"])
        like.opened()
        compare([Navigation.page, Navigation.selectedId], ["mood", 7])
        sad.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(Moods.asked.pop(), "play:mood.sad")
        like.played()
        compare(Moods.asked.pop(), "play:7")
    }

    function test_a_mood_that_fills_leaves_the_others_where_they_were() {
        Moods.say("hearing", { title: "Listening" })
        const page = opened([31, 0, 0, 0, 0])
        const sad = findChild(page, "mood-mood.sad"), before = sad.item, place = findChild(page, "mood-mood.happy").mapToItem(page, 0, 0)
        const now = JSON.parse(Moods.cards([60, 0, 0, 22, 0])).filter(card => card.key === "mood.happy")
        Moods.filled(page.visit, JSON.stringify(now), "[]")
        waitForRendering(page)
        compare(findChild(page, "mood-mood.happy").item.detail, "22 tracks")
        compare(findChild(page, "mood-mood.happy").mapToItem(page, 0, 0), place)
        compare(sad.item, before, "it is the same card")
        compare(sad.item.detail, "31 tracks")
    }

    function test_the_answer_to_another_visit_is_not_taken() {
        const page = opened()
        verify(findChild(page, "moodsSkeleton").visible)
        Moods.arrived(page.visit - 1, Moods.cards([31, 0, 0, 0, 0]), "[]")
        verify(findChild(page, "moodsSkeleton").visible)
        Moods.failed(page.visit)
        verify(findChild(page, "moodsFailed").visible)
        waitForRendering(page)
        press(page, "moodsRetry")
        compare(Moods.asked.filter(what => what === "open").length, 2)
        verify(!findChild(page, "moodsFailed").visible)
    }

    function test_it_looks_again_only_while_it_is_seen_and_there_is_work() {
        Moods.say("hearing", { title: "Listening" })
        Moods.working = true
        const page = opened([31, 0, 0, 0, 0]), tick = findChild(page, "moodsTick")
        compare([tick.running, Moods.watching], [true, 1])
        page.visible = false
        compare([tick.running, Moods.watching], [false, 0])
        page.visible = true
        Moods.working = false
        compare([tick.running, Moods.watching], [false, 1], "finished, it waits to be told")
        page.destroy()
        tryCompare(Moods, "watching", 0)
        verify(Moods.asked.includes("leave:" + Moods.visits))
    }

    function test_the_line_that_ends_does_not_move_the_shelves() {
        Moods.say("hearing", { title: "Listening", detail: "You can play these now.", share: 0.9 })
        const page = opened([31, 0, 0, 0, 0]), shelf = findChild(page, "moodShelf")
        const y = shelf.y
        Moods.say("finished", {})
        waitForRendering(page)
        verify(!findChild(page, "moodsLineTitle").visible)
        compare(shelf.y, y)
    }

    function test_nothing_is_wider_than_the_page_data() { return [{ tag: "360", width: 360 }, { tag: "768", width: 768 }, { tag: "1920", width: 1920 }] }
    function test_nothing_is_wider_than_the_page(row) {
        Moods.say("away", { title: "12 tracks cannot be reached now. Moods goes on when they are.", buttons: [{ act: "pause", text: "Pause it for a while" }, { act: "resume", text: "Try all of them again" }] })
        const page = opened([31, 22, 0, 0, 0], [{ id: 7, title: "A very long title that goes on and on", artist: "Band", cover: "" }])
        page.width = row.width
        waitForRendering(page)
        const over = []
        const look = item => { for (const child of item.children) { if (!child.visible || !(child.width > 0)) continue; const at = child.mapToItem(page, 0, 0); if (at.x < -1 || at.x + child.width > page.width + 1) over.push(child + " " + at.x + "+" + child.width); look(child) } }
        look(page.contentItem)
        compare(over, [])
        verify(findChild(page, "moodShelf").y >= findChild(page, "moodsLine").y + findChild(page, "moodsAct-resume").parent.y + findChild(page, "moodsAct-resume").parent.height, "the buttons have their room")
    }

    function test_the_keyboard_reaches_everything_in_order() {
        Moods.say("away", { title: "Away", buttons: [{ act: "pause", text: "Pause" }, { act: "resume", text: "Try again" }] })
        const page = opened([31, 0, 22, 0, 0], [{ id: 7, title: "Nutshell", artist: "Band", cover: "" }])
        findChild(page, "moodsAct-pause").forceActiveFocus()
        const names = []
        for (let i = 0; i < 4; ++i) { keyClick(Qt.Key_Tab); const at = page.Window.activeFocusItem; names.push(at.Accessible.name || at.text) }
        compare(names[0], "Try again")
        compare(names.slice(1), ["Melancholic, 31 tracks", "Intense, 22 tracks", "Like Nutshell, From Band"])
    }
}
