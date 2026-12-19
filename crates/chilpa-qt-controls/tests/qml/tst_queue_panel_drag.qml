import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.controls
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns"

// Dragging a queued row in the side panel reorders it instead of scrolling the
// list, while keeping the playing row pinned at the top and disabling drag
// while a search filter is active.
TestCase {
    id: test
    name: "QueuePanelDrag"
    when: windowShown
    visible: true
    width: 400
    height: 700

    QueuePanel {
        id: panel
        width: Metrics.rightPanel
        height: 400
    }

    function queueModel() {
        for (const thing of panel.resources)
            if (thing.kind === "queue") return thing
        return null
    }

    function fill(count) {
        const model = queueModel()
        model.key = ""
        model.lastAction = ""
        model.lastRow = -1
        model.movedTo = -1
        model.clear()
        for (let index = 0; index < count; ++index)
            model.append({
                trackId: index + 1, rowKind: 0, number: index + 1,
                title: "Song " + index, artist: "Artist " + index, album: "Record",
                sourceName: "", duration: "3:20", plays: 0, quality: "FLAC",
                tier: 2, available: true, playing: index === 0, selected: false,
                headerLabel: "", headerMeta: "", art: ""
            })
        return model
    }

    function rowCenter(list, drag, index) {
        const item = list.itemAtIndex(index)
        verify(item !== null, "row " + index + " is built")
        return item.mapToItem(drag, item.width / 2, item.height / 2)
    }

    function test_dragging_reorders_without_scrolling() {
        const model = fill(12)
        const list = findChild(panel, "queuePanelList")
        const drag = findChild(panel, "queuePanelDrag")
        verify(list && drag)
        tryVerify(() => list.itemAtIndex(3) !== null, 1000)

        const startScroll = list.contentY
        const from = rowCenter(list, drag, 2)
        const to = rowCenter(list, drag, 1)
        mousePress(drag, from.x, from.y, Qt.LeftButton)
        mouseMove(drag, to.x, to.y)
        verify(drag.dragging, "dragging activates past drag distance")
        verify(findChild(drag, "queueDropLine").visible, "drop indicator shows target slot")
        mouseRelease(drag, to.x, to.y, Qt.LeftButton)

        compare(model.lastAction, "move")
        compare(model.lastRow, 2)
        compare(model.movedTo, 1)
        compare(list.contentY, startScroll, "list did not scroll during drag")
    }

    function test_dragging_down_and_clamping_below_playing_row() {
        const model = fill(5)
        const list = findChild(panel, "queuePanelList")
        const drag = findChild(panel, "queuePanelDrag")
        tryVerify(() => list.itemAtIndex(4) !== null, 1000)

        const first = rowCenter(list, drag, 1)
        const fourth = rowCenter(list, drag, 4)
        mousePress(drag, first.x, first.y, Qt.LeftButton)
        mouseMove(drag, fourth.x, fourth.y)
        mouseRelease(drag, fourth.x, fourth.y, Qt.LeftButton)
        compare(model.lastAction, "move")
        compare(model.lastRow, 1)
        compare(model.movedTo, 4)

        model.lastAction = ""
        model.lastRow = -1
        model.movedTo = -1
        const playing = rowCenter(list, drag, 0)
        const third = rowCenter(list, drag, 3)
        mousePress(drag, third.x, third.y, Qt.LeftButton)
        mouseMove(drag, playing.x, playing.y)
        mouseRelease(drag, playing.x, playing.y, Qt.LeftButton)
        compare(model.lastAction, "move")
        compare(model.lastRow, 3)
        compare(model.movedTo, 1, "drop clamps after the playing row")
    }

    function test_playing_row_and_search_filter_do_not_drag() {
        const model = fill(4)
        const list = findChild(panel, "queuePanelList")
        const drag = findChild(panel, "queuePanelDrag")
        tryVerify(() => list.itemAtIndex(3) !== null, 1000)

        const playing = rowCenter(list, drag, 0)
        const second = rowCenter(list, drag, 2)
        mousePress(drag, playing.x, playing.y, Qt.LeftButton)
        mouseMove(drag, second.x, second.y)
        verify(!drag.dragging, "playing row cannot be dragged")
        mouseRelease(drag, second.x, second.y, Qt.LeftButton)
        compare(model.lastAction, "")

        model.key = "Song"
        const first = rowCenter(list, drag, 1)
        const third = rowCenter(list, drag, 3)
        mousePress(drag, first.x, first.y, Qt.LeftButton)
        mouseMove(drag, third.x, third.y)
        verify(!drag.dragging, "search filter disables queue dragging")
        mouseRelease(drag, third.x, third.y, Qt.LeftButton)
        compare(model.lastAction, "")
    }
}
