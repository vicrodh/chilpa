import QtQuick
import QtTest
import app.chilpa
import "../../qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// From one track to the next, the old cover and words leave to one side as
// the new ones come in, and nothing of it stays once they are in place.
TestCase {
    id: suite
    name: "TrackSlide"
    when: windowShown
    visible: true
    width: 900
    height: 200

    Component { id: factory; PlayerLcd { width: 700 } }
    property var lcd: null
    property var shown: null
    property var saved: ({})
    readonly property var names: ["title", "artist", "album", "path", "art", "steppedBack", "qualityTier"]

    function picture(color) { return "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48"><rect width="48" height="48" fill="' + color + '"/></svg>') }
    // As the bridge does it: everything in one go, the path last.
    function play(name, art, back = false) {
        Player.steppedBack = back
        Player.title = "Title " + name; Player.artist = "Artist " + name; Player.album = "Album " + name
        Player.art = art
        Player.path = "/music/" + name
    }
    function init() {
        for (const name of names) saved[name] = Player[name]
        play("one", picture("#a02020"))
        lcd = createTemporaryObject(factory, suite)
        waitForRendering(lcd)
        shown = findChild(lcd, "coverShown")
        tryCompare(shown, "ready", true)
        tryCompare(findChild(lcd, "coverLeaving"), "ready", true)
        rested()
    }
    function cleanup() {
        for (const name of ["title", "artist", "album", "art", "steppedBack", "qualityTier", "path"]) Player[name] = saved[name]
        Motion.reduced = false
        wait(0)
    }
    function words() { return findChild(lcd, "trackShown") }
    function gone() { return findChild(lcd, "trackLeaving") }
    function old() { return findChild(lcd, "coverLeaving") }
    function rested() {
        const cover = findChild(lcd, "playerCover")
        tryCompare(cover, "turning", false, 3000)
        tryVerify(() => gone().item === null, 3000)
        compare(words().x, 0); compare(words().opacity, 1); compare(words().parent.clip, false)
        compare(shown.width, cover.width); compare(shown.x, 0); compare(old().visible, false)
        compare(String(cover.settled), String(cover.source))
    }
    function halfway() {
        tryVerify(() => words().parent.turn > 0.1 && words().parent.turn < 0.95 && old().visible && shown.visible, 2000, "both are seen on the way")
    }

    function test_the_next_track_pushes_the_old_one_out_to_the_left() {
        play("two", picture("#2020a0"))
        compare(gone().item.track.title, "Title one", "what leaves is the track before")
        compare(gone().item.track.artist, "Artist one")
        const live = findChild(lcd, "playerOrigin")
        compare(gone().item.originSize, live.iconSize, "the icon beside the context keeps its size")
        halfway()
        verify(gone().x < 0 && words().x > 0)
        verify(words().parent.clip, "the words stay inside their room")
        compare(old().x, 0)
        fuzzyCompare(shown.x + shown.width, Metrics.lcdArt, 0.01)
        verify(old().width + shown.width <= Metrics.lcdArt, "the covers never overlap")
        rested()
    }
    function test_the_previous_track_comes_back_from_the_left() {
        play("zero", picture("#20a020"), true)
        halfway()
        verify(gone().x > 0 && words().x < 0)
        compare(shown.x, 0)
        fuzzyCompare(old().x + old().width, Metrics.lcdArt, 0.01)
        rested()
    }
    function test_the_same_record_keeps_its_cover_still() {
        play("two", Player.art)
        verify(gone().item !== null)
        wait(60)
        compare(shown.width, Metrics.lcdArt); compare(old().visible, false)
        rested()
    }
    function test_skipping_fast_ends_on_the_last_one() {
        const colors = ["#111111", "#222222", "#333333", "#444444"]
        for (let i = 0; i < colors.length; ++i) { play("skip" + i, picture(colors[i])); wait(70) }
        rested()
        compare(String(findChild(lcd, "playerCover").source), String(Player.art))
        play("after", picture("#555555"))
        compare(gone().item.track.title, "Title skip3")
        rested()
    }
    function test_a_track_without_a_cover_slides_in_and_takes_one_that_comes_late() {
        play("bare", "")
        tryVerify(() => shown.width > 0, 1000)
        Player.art = picture("#808000")
        rested()
        verify(shown.ready)
    }
    function test_a_cover_that_cannot_be_read_does_not_keep_the_old_one() {
        ignoreWarning(/missing-cover/)
        play("broken", "file:///nowhere/missing-cover.png")
        rested()
        verify(!shown.ready)
    }
    function test_new_words_of_the_same_track_change_in_place() {
        Player.title = "Title one, corrected"
        wait(30)
        compare(gone().item, null)
        play("two", Player.art)
        compare(gone().item.track.title, "Title one, corrected")
        rested()
    }
    function test_with_reduced_motion_nothing_slides() {
        Motion.reduced = true
        play("two", picture("#2020a0"))
        wait(20)
        rested()
    }
    function test_hidden_it_changes_at_once() {
        lcd.visible = false
        play("two", picture("#2020a0"))
        wait(20)
        compare(gone().item, null)
        lcd.visible = true
        tryCompare(shown, "ready", true)
        rested()
    }
}
