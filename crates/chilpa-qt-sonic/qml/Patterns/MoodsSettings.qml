import QtQuick
import app.chilpa.kit
import app.chilpa.sonic
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"

// What Moods adds to Settings beyond its rows: it asks before it throws away
// what it learned, and its rows follow a switch turned from anywhere else and
// what a press is answered with, which comes a moment later.
Item {
    id: moods
    required property var rows
    property bool current: false

    // Whether the press was one of these.
    function press(key) {
        if (key !== "moods.forget") return false
        forgetting.open()
        return true
    }
    Connections { target: Prefs; function onRevChanged() { if (moods.current) moods.rows.refresh() } }
    MoodsWatch { shown: moods.current }
    Connections { target: Moods; function onFaceChanged() { if (moods.current) moods.rows.refresh() } }
    ConfirmationDialog {
        id: forgetting
        objectName: "moodsForgetConfirmation"
        title: I18n.tr("Remove what Moods learned?", I18n.rev)
        message: I18n.tr("This deletes the results and the models, and turns Moods off. Tracks you took out of a mood stay out if you turn it on again.", I18n.rev)
        confirmText: I18n.tr("Remove", I18n.rev)
        destructive: true
        onConfirmed: moods.rows.press("moods.forget")
    }
}
