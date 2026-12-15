import QtQuick
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns"
import QtTest
import app.chilpa
import app.chilpa.controls
import app.chilpa.playlists

// Saving the queue as a playlist asks for its form first; the button
// itself saves nothing.
TestCase {
    name: "QueueSave"
    when: windowShown
    visible: true
    width: 420
    height: 520

    QueuePanel { id: panel; width: 400; height: 500 }
    SignalSpy { id: asked; target: AddToPlaylist; signalName: "queueAsked" }

    function test_save_as_playlist_opens_the_form_with_a_name() {
        Playlists.created = []
        mouseClick(findChild(panel, "queueSave"))
        compare(asked.count, 1)
        verify(asked.signalArguments[0][0].startsWith("Queue · "), "named after the queue and the moment")
        compare(Playlists.created, [], "nothing saved before the form")
    }
}
