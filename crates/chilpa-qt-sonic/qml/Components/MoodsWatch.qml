import QtQuick
import QtQuick.Window
import app.chilpa.kit
import app.chilpa.sonic
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Follows how Moods goes for a page that shows it: with the page off screen,
// or the window hidden or minimised, nobody is told anything, and it looks
// again by itself only while there is work going on.
Item {
    id: watch
    property bool shown: true
    readonly property bool active: shown && visible && Window.window !== null && Window.window.visible && Window.window.visibility !== Window.Minimized
    property bool told: false
    function tell() {
        if (told === active) return
        told = active
        Moods.watch(active)
    }
    onActiveChanged: tell()
    Component.onCompleted: tell()
    Component.onDestruction: if (told) Moods.watch(false)
    Timer {
        objectName: "moodsTick"
        interval: Motion.refresh
        repeat: true
        running: watch.active && Moods.working
        onTriggered: Moods.look()
    }
    // The line is written in the language it was read in.
    Connections { target: I18n; function onRevChanged() { if (watch.active) Moods.look() } }
}
