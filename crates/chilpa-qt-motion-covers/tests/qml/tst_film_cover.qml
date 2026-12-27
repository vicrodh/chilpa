import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/motion/covers/qml/Components"

TestCase {
    id: test
    name: "FilmCover"
    when: windowShown
    visible: true
    width: 300
    height: 300
    readonly property var shape: [640, 640, 0, 0, 0, 409600, 640, 640]

    Component { id: factory; FilmCover { width: 220; height: 220 } }

    function init() { Motion.reduced = false; turn("true") }
    function cleanup() { turn("") }
    function turn(value) { SettingsModel.preferences = {"appearance.movingCoversImmersive": value}; Prefs.rev++ }
    function make(set) {
        const made = createTemporaryObject(factory, test, set)
        verify(made)
        return made
    }
    function part(cover, name) { return Array.from(cover.data).concat(Array.from(cover.resources)).find(one => one.objectName === name) }
    // What the bridge was last asked for besides holding.
    function last(cover) { return part(cover, "filmFrames").asked.filter(one => one[0] !== "hold").pop() }
    function opened(cover) { tryVerify(() => last(cover) !== undefined && last(cover)[0] === "open") }

    function test_plays_the_record_on_the_card_that_draws_the_window() {
        const cover = make({ album: 7 })
        opened(cover)
        compare(last(cover), ["open", 7, "/dev/dri/renderD128"])
    }

    function test_nothing_is_opened_when_it_may_not_move_data() {
        return [
            { tag: "turned off", setting: "false", album: 7 },
            { tag: "never set", setting: "", album: 7 },
            { tag: "no record", setting: "true", album: 0 },
            { tag: "one of a plugin", setting: "true", album: -3 },
            { tag: "reduced motion", setting: "true", album: 7, reduced: true },
            { tag: "a card that cannot", setting: "true", album: 7, card: "" },
            { tag: "hidden", setting: "true", album: 7, visible: false },
        ]
    }
    function test_nothing_is_opened_when_it_may_not_move(data) {
        turn(data.setting)
        Motion.reduced = data.reduced === true
        const cover = make({ album: data.album, visible: data.visible !== false })
        if (data.card !== undefined) part(cover, "filmSurface").card = data.card
        wait(400)
        verify(!part(cover, "filmFrames").asked.some(one => one[0] === "open"))
        verify(!cover.moving)
    }

    function test_each_picture_is_taken_once_drawn_and_the_cover_is_back_at_the_end() {
        const cover = make({ album: 7 }), frames = part(cover, "filmFrames"), surface = part(cover, "filmSurface")
        opened(cover)
        frames.arrived(5, shape, true, false)
        verify(surface.filled)
        compare(last(cover), ["taken"])
        frames.ended()
        verify(!surface.filled)
    }

    function test_leaving_ends_the_program_data() {
        return [{ tag: "hidden", stop: cover => { cover.visible = false } }, { tag: "turned off", stop: () => turn("false") }]
    }
    function test_leaving_ends_the_program(data) {
        const cover = make({ album: 7 }), frames = part(cover, "filmFrames"), surface = part(cover, "filmSurface")
        opened(cover)
        frames.arrived(5, shape, true, false)
        data.stop(cover)
        tryCompare(surface, "filled", false)
        compare(last(cover), ["close"])
    }

    function test_a_picture_the_renderer_refuses_ends_it() {
        const cover = make({ album: 7 }), surface = part(cover, "filmSurface")
        opened(cover)
        surface.refused()
        compare(last(cover), ["close"])
        wait(400)
        compare(last(cover), ["close"])
    }

    function test_another_record_never_shows_the_picture_of_the_one_before() {
        const cover = make({ album: 7 }), surface = part(cover, "filmSurface")
        opened(cover)
        part(cover, "filmFrames").arrived(5, shape, true, false)
        cover.album = 8
        verify(!surface.filled)
        compare(last(cover), ["close"])
        tryVerify(() => last(cover)[0] === "open" && last(cover)[1] === 8)
    }

    function opens(cover) { return part(cover, "filmFrames").asked.filter(one => one[0] === "open").length }

    // On Wayland a minimized window says so for an instant and then that it is
    // an ordinary one again: only that nobody sees it stays true.
    function test_a_window_nobody_sees_ends_the_program_and_starts_no_other() {
        const cover = make({ album: 7 }), surface = part(cover, "filmSurface")
        opened(cover)
        part(cover, "filmFrames").arrived(5, shape, true, false)
        cover.visible = false
        cover.visible = true
        wait(400)
        compare(opens(cover), 1, "an instant away does not start it again")
        verify(surface.filled)
        surface.exposed = false
        tryCompare(surface, "filled", false)
        compare(last(cover), ["close"])
        wait(400)
        compare(opens(cover), 1, "nothing starts while nobody sees it")
        surface.exposed = true
        tryVerify(() => opens(cover) === 2)
    }

    function test_what_changes_the_video_starts_it_again_data() {
        return [
            { tag: "another cover", change: cover => { cover.chosenRev++ } },
            { tag: "the renderer went away", change: cover => { const s = part(cover, "filmSurface"), was = s.card; s.card = ""; s.card = was } },
            { tag: "it had ended", change: cover => { part(cover, "filmFrames").ended(); cover.visible = false; cover.visible = true } },
        ]
    }
    function test_what_changes_the_video_starts_it_again(data) {
        const cover = make({ album: 7 })
        opened(cover)
        data.change(cover)
        tryVerify(() => opens(cover) === 2)
    }
}
