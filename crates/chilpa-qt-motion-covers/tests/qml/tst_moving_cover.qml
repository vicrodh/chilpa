import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/motion/covers/qml/Components"

TestCase {
    id: test
    name: "MovingCover"
    when: windowShown
    visible: true
    width: 300
    height: 300

    Component { id: factory; MovingCover { width: 220; height: 220; shaded: true } }

    function init() { Motion.reduced = false; turn("true") }
    function cleanup() { turn("") }
    function turn(value) { SettingsModel.preferences = {"appearance.movingCovers": value}; Prefs.rev++ }
    function make(set) {
        const made = createTemporaryObject(factory, test, set)
        verify(made)
        return made
    }
    function part(cover, name) { return Array.from(cover.data).concat(Array.from(cover.resources)).find(one => one.objectName === name) }
    // What the bridge was last asked for besides holding.
    function last(cover) { return part(cover, "movingFrames").asked.filter(one => one[0] !== "hold").pop() }

    function test_opens_the_record_at_the_pixels_it_is_drawn() {
        const cover = make({ album: 7 })
        tryVerify(() => last(cover) !== undefined && last(cover)[0] === "open")
        compare(last(cover), ["open", 7, Math.round(220 * cover.Screen.devicePixelRatio)])
    }

    function test_nothing_is_opened_when_it_may_not_move_data() {
        return [
            { tag: "turned off", setting: "false", album: 7 },
            { tag: "never set", setting: "", album: 7 },
            { tag: "no record", setting: "true", album: 0 },
            { tag: "one of a plugin", setting: "true", album: -3 },
            { tag: "reduced motion", setting: "true", album: 7, reduced: true },
            { tag: "no shaders", setting: "true", album: 7, shaded: false },
            { tag: "hidden", setting: "true", album: 7, visible: false },
        ]
    }
    function test_nothing_is_opened_when_it_may_not_move(data) {
        turn(data.setting)
        Motion.reduced = data.reduced === true
        const cover = make({ album: data.album, shaded: data.shaded !== false, visible: data.visible !== false })
        wait(400)
        verify(!part(cover, "movingFrames").asked.some(one => one[0] === "open"))
        verify(!cover.moving)
    }

    function test_each_frame_is_taken_once_it_was_drawn_and_an_empty_one_shows_the_cover() {
        const cover = make({ album: 7 }), frames = part(cover, "movingFrames"), surface = part(cover, "movingSurface")
        tryVerify(() => last(cover) !== undefined && last(cover)[0] === "open")
        frames.arrived("a frame")
        verify(surface.filled)
        compare(last(cover), ["taken"])
        frames.arrived(null)
        verify(!surface.filled)
    }

    function test_hiding_it_or_turning_it_off_closes_it_and_lets_go() {
        const cover = make({ album: 7 }), frames = part(cover, "movingFrames"), surface = part(cover, "movingSurface")
        for (const [stop, start] of [[() => cover.visible = false, () => cover.visible = true], [() => turn("false"), () => turn("true")]]) {
            tryVerify(() => last(cover) !== undefined && last(cover)[0] === "open")
            frames.arrived("a frame")
            stop()
            tryCompare(surface, "filled", false)
            compare(last(cover), ["close"])
            start()
        }
        tryVerify(() => last(cover)[0] === "open")
    }

    function test_another_record_never_shows_the_frame_of_the_one_before() {
        const cover = make({ album: 7 }), frames = part(cover, "movingFrames"), surface = part(cover, "movingSurface")
        tryVerify(() => last(cover) !== undefined && last(cover)[0] === "open")
        frames.arrived("a frame")
        cover.album = 8
        verify(!surface.filled)
        compare(last(cover), ["close"])
        tryVerify(() => last(cover)[0] === "open" && last(cover)[1] === 8)
    }

    function test_a_cover_chosen_meanwhile_is_asked_about_again() {
        const cover = make({ album: 7 }), frames = part(cover, "movingFrames")
        tryVerify(() => last(cover) !== undefined && last(cover)[0] === "open")
        cover.chosenRev++
        tryVerify(() => frames.asked.filter(one => one[0] === "open").length === 2)
    }

    function test_it_asks_again_when_every_thread_was_held() {
        const cover = make({ album: 7 }), frames = part(cover, "movingFrames"), later = part(cover, "later")
        const opened = () => frames.asked.filter(one => one[0] === "open").length
        frames.busy = true
        later.interval = 50
        tryVerify(() => opened() >= 2)
        frames.busy = false
        tryCompare(later, "running", false)
        const count = opened()
        wait(500)
        verify(opened() <= count + 1)
        verify(!later.running)
    }
}
