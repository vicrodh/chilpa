import QtQuick
import QtQuick.Controls.Basic
import QtTest
import "../../qml/Components"
import "../../qml/Primitives"

// A grid grouped by year, artist or anything else: the row that opens a group
// is taller, so the list moves its origin while it scrolls (issue 63).
TestCase {
    name: "ScrollMemoryGroups"
    when: windowShown
    visible: true
    width: 300; height: 400
    ListView {
        id: grouped
        width: 240; height: 360; model: 300
        reuseItems: true
        cacheBuffer: 240
        topMargin: 4; bottomMargin: 4
        boundsBehavior: Flickable.StopAtBounds
        delegate: Rectangle { required property int index; width: 240; height: (index % 5 === 0 ? 44 : 0) + 120 }
    }
    ScrollMemory { id: memory; viewport: grouped; key: "grouped" }

    function notches(count, delta) {
        let last = grouped.contentY, stalls = 0
        for (let i = 0; i < count; ++i) {
            mouseWheel(grouped, 120, 180, 0, delta)
            wait(40)
            if (Math.abs(grouped.contentY - last) < 1) ++stalls
            last = grouped.contentY
        }
        tryVerify(() => !grouped.moving, 3000)
        return stalls
    }

    function test_the_wheel_moves_a_list_whose_origin_moves_both_ways() {
        memory.restore()
        wait(50)
        const top = grouped.contentY
        const stalledDown = notches(30, -120)
        const bottom = grouped.contentY
        // Without the memory the same thirty notches go about 1,100 px.
        verify(bottom - top > 800, "thirty notches down moved " + (bottom - top))
        compare(stalledDown, 0, "no notch down was undone")
        const stalledUp = notches(15, 120)
        verify(bottom - grouped.contentY > 350, "fifteen notches back up moved " + (bottom - grouped.contentY))
        compare(stalledUp, 0, "no notch up was undone")
    }

    function test_a_restored_position_still_follows_the_origin_until_the_user_moves() {
        Visit.keep("grouped-restore", 900)
        memory.restoredOn = null // another page, not another key of the same one
        memory.key = "grouped-restore"
        wait(50)
        verify(!memory.userMoved)
        compare(Math.round(grouped.contentY - memory.origin()), 900)
    }
}
