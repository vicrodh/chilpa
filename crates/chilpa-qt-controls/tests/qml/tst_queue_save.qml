import QtQuick
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/controls/qml/Screens"
import QtTest
import app.chilpa
import app.chilpa.controls
import app.chilpa.playlists

// Saving a queue as a playlist asks for its form first, from the panel and
// from the Queues screen alike; the button itself saves nothing.
TestCase {
    name: "QueueSave"
    when: windowShown
    visible: true
    width: 420
    height: 520

    // Below the panel: the panel's button is clicked by the pointer.
    ListenListScreen { id: queues; width: 1100; height: 700 }
    QueuePanel { id: panel; width: 400; height: 500 }
    SignalSpy { id: asked; target: AddToPlaylist; signalName: "queueAsked" }

    function init() { asked.clear() }

    function test_save_as_playlist_opens_the_form_with_a_name() {
        Playlists.created = []
        mouseClick(findChild(panel, "queueSave"))
        compare(asked.count, 1)
        verify(asked.signalArguments[0][0].startsWith("Queue · "), "named after the queue and the moment")
        compare(asked.signalArguments[0][1], 0, "the panel saves the live queue")
        compare(Playlists.created, [], "nothing saved before the form")
    }

    // The tab in view, by its id, under the name a plain save gave it: a lone
    // queue is labeled "Now playing" but is not called that.
    function test_the_queues_screen_asks_the_form_for_the_tab_in_view() {
        const before = ListenList.snapshot
        ListenList.command("select", "2", "")
        ListenList.lastAction = ""
        findChild(queues, "queueSavePlaylist").clicked()
        compare(asked.count, 1)
        compare([asked.signalArguments[0][0], asked.signalArguments[0][1]], ["Other", 2])
        compare(ListenList.lastAction, "", "nothing saved before the form")
        ListenList.snapshot = JSON.stringify({selected: "1", active: "1", name: "Now playing", save_name: "Queue", tabs: [{id: "1", name: "Now playing", count: 3}]})
        findChild(queues, "queueSavePlaylist").clicked()
        compare([asked.signalArguments[1][0], asked.signalArguments[1][1]], ["Queue", 1])
        ListenList.snapshot = before
    }
}
