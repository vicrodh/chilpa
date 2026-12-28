import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.sonic
import "../../qml/Screens"

// A mood opened: what its head offers, the row's own action, and what is said
// when a track goes, comes back or could not be let go.
TestCase {
    id: test
    name: "MoodScreen"
    when: windowShown
    visible: true
    width: 1100
    height: 800

    Component { id: screenOf; MoodScreen { width: 1100; height: 800; key: "mood.sad" } }
    Component { id: likeOf; MoodScreen { width: 1100; height: 800; track: 7 } }

    function init() { Moods.reset(); Navigation.went = []; Navigation.page = "" }

    function opened(from) {
        const page = createTemporaryObject(from || screenOf, test), mood = page.data.length ? findPage(page) : null
        const tracks = findOwn(page, "moodTracks")
        for (let i = 1; i <= 3; ++i)
            tracks.append({ trackId: i, rowKind: 0, number: i, title: "Track " + i, artist: "Band", album: "Record", sourceName: "", duration: "3:00", plays: 0,
                quality: "FLAC", tier: 2, available: true, playing: false, selected: false, headerLabel: "", headerMeta: "", art: "" })
        return { page: page, mood: mood, tracks: tracks }
    }
    function findOwn(page, name) { for (const child of page.resources) if (child.objectName === name) return child; return null }
    function findPage(page) { return findOwn(page, "moodPage") }

    function test_its_head_offers_what_there_is_to_do() {
        const { page, mood } = opened()
        compare(Moods.asked, ["load:mood.sad"])
        verify(findChild(page, "moodSkeleton").visible)
        mood.show("Melancholic", 3)
        waitForRendering(page)
        verify(!findChild(page, "moodSkeleton").visible)
        const hero = findChild(page, "moodHero")
        compare(hero.name, "Melancholic")
        verify(hero.meta.endsWith("3 artists"), hero.meta)
        hero.play(); hero.shuffle()
        mouseClick(findChild(page, "moodTag"))
        compare(Moods.asked.slice(1), ["play", "shuffle", "tag"])
        mood.kept(3)
        verify(findChild(page, "undoText").text.includes("Melancholic"))
        verify(!findChild(page, "undoButton").visible)
    }

    function test_it_opens_at_its_top_and_stays_where_it_is_moved() {
        const { page, mood } = opened(), rows = page.scrollView
        page.height = 400
        waitForRendering(page)
        mood.show("Melancholic", 3)
        waitForRendering(page)
        tryVerify(() => Math.abs(rows.contentY - rows.originY) < 1, 1000, rows.contentY + " " + rows.originY)
        rows.contentY = rows.originY + 60
        const moved = rows.contentY
        page.width = 700
        waitForRendering(page)
        verify(rows.contentY > rows.originY + 1, "whoever moved it is left where they are: " + moved)
    }

    // Its head, its tracks and the window's width come in any order.
    function test_it_stays_at_its_top_whatever_comes_first_data() {
        return [{ tag: "head", steps: "hrw" }, { tag: "rows", steps: "rhw" }, { tag: "width", steps: "whr" }, { tag: "width between", steps: "hwr" }, { tag: "rows last", steps: "wrh" }, { tag: "head last", steps: "rwh" }]
    }
    function test_it_stays_at_its_top_whatever_comes_first(data) {
        for (const pause of [-1, 0, 5, 30]) {
            const { page, mood, tracks } = opened(), rows = page.scrollView
            const row = Object.assign({}, tracks.get(0))
            tracks.clear()
            page.height = 400
            for (const step of data.steps) {
                if (step === "h") mood.show("Melancholic", 40)
                else if (step === "w") page.width = 380
                else for (let i = 1; i <= 40; ++i) tracks.append(Object.assign({}, row, { trackId: i, number: i }))
                if (pause >= 0) wait(pause)
            }
            waitForRendering(page)
            wait(60)
            verify(Math.abs(rows.contentY - rows.originY) < 1, pause + ": " + rows.contentY + " " + rows.originY)
        }
    }

    function test_it_is_kept_as_a_playlist_with_a_name() {
        const { page, mood } = opened()
        mood.show("Melancholic", 3)
        waitForRendering(page)
        mouseClick(findChild(page, "moodSave"))
        const field = findChild(page.Window.window.contentItem, "saveMoodName") || findChild(page, "saveMoodName")
        tryVerify(() => field.editing)
        compare(field.text, "Melancholic")
        field.text = " Rainy "
        keyClick(Qt.Key_Return)
        compare(Moods.asked.pop(), "save:Rainy")
        mood.saved(12)
        compare([Navigation.page, Navigation.selectedId], ["playlist", 12])
    }

    function test_not_this_one_says_so_and_can_be_taken_back() {
        const { page, mood } = opened()
        mood.twice = { 2: 3 }
        mood.show("Melancholic", 3)
        waitForRendering(page)
        const list = findChild(page, "moodList")
        compare(list.rowAction.text, "Not this one")
        compare([list.rowNote(1), list.rowNote(2)], ["", "3 copies"])
        list.rowActed(1)
        compare(Moods.asked.pop(), "reject:1")
        mood.rejected("Interlude")
        verify(findChild(page, "undoText").text.includes("“Interlude”"))
        waitForRendering(page)
        mouseClick(findChild(page, "undoButton"))
        compare(Moods.asked.pop(), "undo")
        verify(!findChild(page, "moodUndo").visible)
        mood.refused("disk full")
        compare(findChild(page, "undoText").text, "That change couldn't be saved. disk full")
        verify(!findChild(page, "undoButton").visible, "there is nothing to undo")
        waitForRendering(page)
        mouseClick(findChild(page, "undoClose"))
        verify(!findChild(page, "moodUndo").visible)
    }

    function test_what_sounds_like_a_track_has_nothing_to_turn_down() {
        const { page, mood } = opened(likeOf)
        compare(Moods.asked, ["load:7"])
        mood.show("Nutshell", 3)
        waitForRendering(page)
        compare(findChild(page, "moodHero").name, "Like Nutshell")
        compare(findChild(page, "moodList").rowAction, null)
        verify(!findChild(page, "moodTag").visible)
        verify(findChild(page, "moodSave").visible)
    }

    function test_nothing_to_show_says_why_data() {
        return [{ tag: "gone", from: likeOf, more: { gone: true }, text: "This track is no longer in your library." },
            { tag: "alone", from: likeOf, text: "Nothing in your library sounds close enough yet." },
            { tag: "few", from: screenOf, text: "Not enough tracks yet" }]
    }
    function test_nothing_to_show_says_why(row) {
        const { page, mood } = opened(row.from)
        mood.show("Nutshell", 0, row.more)
        compare(findChild(page, "moodNothing").text, row.text)
        verify(!findChild(page, "moodSave").visible)
    }

    function test_a_mood_that_was_not_read_is_asked_for_again() {
        const { page, mood } = opened()
        mood.failed = true
        waitForRendering(page)
        compare(findChild(page, "moodNothing").text, "Couldn't load your moods.")
        mouseClick(findChild(page, "moodRetry"))
        compare(Moods.asked, ["load:mood.sad", "load:mood.sad"])
    }

    function test_its_buttons_and_its_line_fit_a_narrow_page() {
        const { page, mood } = opened()
        page.width = 360
        mood.show("Melancholic", 3)
        mood.rejected("A very long title that goes on and on and on")
        waitForRendering(page)
        for (const name of ["moodSave", "moodTag", "moodUndo", "undoButton", "undoClose"]) {
            const item = findChild(page, name), at = item.mapToItem(page, 0, 0)
            verify(at.x >= 0 && at.x + item.width <= 360, name + " " + at.x + "+" + item.width)
        }
    }
}
