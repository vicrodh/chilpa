import QtQuick
import QtQuick.Window
import QtTest
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

TestCase {
    id: test
    name: "StatusArea"
    when: windowShown
    width: 400
    height: 200
    visible: true
    StatusArea { id: area; width: 300; text: "Waiting" }
    function init() { Pulse.automatic = false; Motion.reduced = false; area.visible = true; area.indeterminate = false; area.progress = -1; area.reserveProgress = true }
    function cleanup() { area.indeterminate = false; Pulse.automatic = true; Motion.reduced = false }
    function sweep() { return findChild(area, "statusSweep") }
    function test_the_bar_shows_a_share_a_sweep_or_nothing_in_the_same_room() {
        const height = area.height, bar = findChild(area, "statusProgress")
        verify(!bar.visible)
        area.indeterminate = true
        verify(bar.visible && sweep().visible)
        area.progress = 0.5
        verify(bar.visible && !sweep().visible, "a share known is the one shown")
        compare(findChild(area, "statusShare").width, bar.width / 2)
        area.indeterminate = false
        area.progress = -1
        verify(!bar.visible)
        compare(area.height, height)
    }
    function test_it_moves_only_while_seen_and_with_motion() {
        area.indeterminate = true
        compare(area.moving, true)
        const from = sweep().x
        Pulse.ms = Pulse.ms + Pulse.period
        verify(sweep().x !== from)
        area.visible = false
        compare(area.moving, false)
        area.visible = true
        test.Window.window.visibility = Window.Minimized
        tryCompare(area, "moving", false)
        test.Window.window.visibility = Window.Windowed
        tryCompare(area, "moving", true)
        Motion.reduced = true
        compare(area.moving, false)
        const still = sweep().x
        Pulse.ms = Pulse.ms + Pulse.period
        compare(sweep().x, still)
        verify(still >= 0 && still + sweep().width <= area.width, "still, it is whole")
    }
}
