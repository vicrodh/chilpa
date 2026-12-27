import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// Moods with made-up music: its line in each of its states, a mood that waits
// for tracks, the shelves, the question and what is said after a change.
TitledFlow {
    id: gallery
    title: "Moods"
    readonly property int wide: Metrics.linkModal
    readonly property var lines: [
        { title: "Downloading Moods", detail: "", share: 0.4, buttons: [{ act: "cancel", text: "Cancel" }] },
        { title: "Getting your music ready…", detail: "", share: null, buttons: [{ act: "pause", text: "Pause" }] },
        { title: "Listening to what you've played · 340 of 2264 · about 6 min left", detail: "You can play these now. They grow as more tracks are ready.", share: 0.15, buttons: [{ act: "pause", text: "Pause" }] },
        { title: "12 tracks cannot be reached now. Moods goes on when they are.", detail: "", share: null, buttons: [{ act: "pause", text: "Pause" }, { act: "resume", text: "Try again" }] },
        { title: "The download didn't finish.", detail: "The server did not answer.", share: null, failed: true, buttons: [{ act: "ask", text: "Try again" }] }]

    Repeater { model: gallery.lines; ProgressLine { required property var modelData; width: gallery.wide; said: modelData; working: modelData.act === "cancel" } }
    FirstRun { width: gallery.wide; played: 2264; action: "Turn on Moods" }
    EmptyMood { width: implicitWidth; height: implicitHeight; name: "Party"; detail: "Not enough tracks yet" }
    MoodShelf { width: gallery.wide; waiting: "Not enough tracks yet"; moods: [{ key: "a", name: "Relaxed", tracks: 340, enough: true, covers: [] }, { key: "b", name: "Party", tracks: 3, enough: false, covers: [] }] }
    LikeShelf { width: gallery.wide; seeds: [{ id: 1, title: "Nutshell", artist: "The Band", cover: "" }] }
    UndoLine { width: gallery.wide; text: "“Interlude” won't show up in Melancholic again"; undoable: true }
    PillButton { text: "Turn on Moods?"; onClicked: question.open() }
    MoodsConsent { id: question; asks: ({ revision: 1, permissions: [{ kind: "storage", domains: [], says: "" }], size: "64 MB", models_bytes: 1 }) }
    PillButton { text: "Save as playlist…"; onClicked: naming.ask("Relaxed") }
    SaveMood { id: naming }
    MoodsSettings { rows: null }
    MoodsConsentHost {}
    MoodsWatch { shown: false }
}
