import QtQuick
import "qrc:/qt/qml/app/chilpa/queues/qml/Components"
import "qrc:/qt/qml/app/chilpa/queues/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns"
import QtTest
import app.chilpa
import app.chilpa.controls
import "../../../chilpa-qt/qml/Components"
import "../../../chilpa-qt/qml/Patterns"
import "../../qml/Components"

// Where the window shows the A-B loop, the timer and infinite play: the
// seek bar and the foot of the queue.
TestCase {
    name: "LoopAndTimerPlaces"
    when: windowShown
    visible: true
    width: 760
    height: 520

    SeekBar { id: bar; width: 400; duration: 200; position: 10 }
    QueueFooter { id: foot; y: 60; width: 400 }
    SignalSpy { id: asked; target: foot; signalName: "timer" }
    SignalSpy { id: searched; target: foot; signalName: "searched" }
    QueuePanel { id: panel; x: 420; y: 300; width: 300; height: 200 }

    function marks() {
        const found = []
        const collect = (item) => { for (const child of item.children) { if (child.objectName === "loopMark") found.push(child); collect(child) } }
        collect(bar)
        return found.map(mark => Math.round(mark.x + mark.width / 2)).sort((a, b) => a - b)
    }

    function test_the_seek_bar_marks_the_loop_where_it_is() {
        compare(marks(), [], "no loop, no marks")
        bar.loopStart = 50
        compare(marks(), [100], "its start, a quarter of the way")
        bar.loopEnd = 150
        compare(marks(), [100, 300])
        bar.duration = 0
        compare(marks(), [], "nowhere to put them on a track of unknown length")
        bar.duration = 200
        bar.loopStart = -1
        bar.loopEnd = -1
    }

    function test_a_queue_row_opens_its_menu() {
        const list = (function seek(item) {
            if (item instanceof ListView) return item
            for (const child of item.children) { const found = seek(child); if (found) return found }
            return null
        })(panel)
        // Tall enough that the second row is not under the foot.
        panel.height = 420
        list.model.clear()
        list.model.append({ title: "First", artist: "Band", duration: "3:00", playing: true, art: "", trackId: 1 })
        list.model.append({ title: "Second", artist: "Band", duration: "4:00", playing: false, art: "", trackId: 2 })
        tryVerify(() => list.itemAtIndex(1) !== null)
        const row = list.itemAtIndex(1)
        const menu = findChild(panel, "queueRowMenu")
        verify(menu)
        waitForRendering(list)
        wait(Qt.styleHints.mouseDoubleClickInterval)
        mouseClick(row, row.width / 3, row.height / 2, Qt.RightButton)
        tryCompare(menu, "opened", true, 1000, "a right click on a row opens its menu, the same the Queues screen shows")
        compare(menu.row, 1)
        menu.close()
        list.model.clear()
        panel.height = 200
    }

    function test_the_queue_panel_reads_the_timer_and_opens_it_over_its_foot() {
        const button = findChild(panel, "queueTimer")
        Controls.sleepLeft = "12m"
        compare(button.tone, "accent", "a running timer lights the clock")
        compare(button.tip, "Stops in 12m", "and says what is left")
        Controls.sleepLeft = ""
        compare(button.tone, "secondary")
        compare(button.tip, "Sleep timer")
        mouseClick(button)
        const timer = findChild(panel, "sleepTimer")
        tryVerify(() => timer.opened)
        verify(timer.y < 0, "above the foot, not in the middle of the window")
        timer.close()
        tryVerify(() => !timer.opened)
    }

    function test_infinite_play_is_one_click_in_the_queue_s_foot_and_lit_while_on() {
        const button = findChild(panel, "queueInfinite")
        verify(button && button.visible)
        compare(button.tone, "secondary")
        compare(button.tip, "Infinite play")
        mouseClick(button)
        verify(Controls.infinite, "the click turns it on where it is kept")
        compare(button.tone, "accent", "lit while on")
        verify(button.tip.indexOf("comes in when it runs out") > 0, button.tip)
        mouseClick(button)
        verify(!Controls.infinite, "and off again")
        compare(button.tone, "secondary")
    }

    function test_the_foot_of_the_queue_shows_what_is_left_of_the_timer() {
        const button = findChild(foot, "queueTimer")
        compare(button.tip, "Sleep timer")
        foot.sleepLeft = "29m"
        compare(button.tip, "Stops in 29m")
        mouseClick(button)
        compare(asked.count, 1)
        foot.sleepLeft = ""
    }

    function test_the_search_opens_over_the_actions_and_folds_back() {
        const open = findChild(foot, "queueSearchOpen"), field = findChild(foot, "queueSearch")
        compare(field.visible, false, "folded: only the magnifier")
        mouseClick(open)
        verify(foot.searching)
        tryCompare(field, "width", foot.width - 12, 1000, "it opens to the left over the actions")
        tryVerify(() => field.editing, 1000, "and takes the keyboard")
        tryCompare(findChild(foot, "queueActions"), "opacity", 0, 1000, "the actions fade out under it")
        keyClick(Qt.Key_I)
        compare(searched.count, 1)
        compare(searched.signalArguments[0][0], "i")
        keyClick(Qt.Key_Escape)
        verify(!foot.searching, "Escape folds it back")
        compare(searched.signalArguments[searched.count - 1][0], "", "and empties the search")
        tryCompare(field, "visible", false, 1000)
    }
}
