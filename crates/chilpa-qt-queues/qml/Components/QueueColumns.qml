import QtQuick
import app.chilpa.queues
import app.chilpa
import app.chilpa.controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// Which columns the queues show, kept between runs, and the button that
// chooses them. The genre, the label and the year are read only while one of
// their columns is shown.
AlbumColumnsGear {
    id: chooser
    objectName: "queueColumns"
    // The queue on screen, and what changes when its tracks do.
    property string queue: ""
    property string revision: ""
    readonly property var usual: ["index", "source", "rating", "quality", "favorite"]
    readonly property bool wanted: ["genre", "label", "year"].some(name => shown.indexOf(name) >= 0)
    readonly property var facts: QueueFacts

    function kept() {
        try { const columns = JSON.parse(SettingsModel.kept("ui.queue.columns")); if (Array.isArray(columns)) return columns } catch (error) {}
        return usual
    }
    function look() { if (wanted) QueueFacts.show(queue, Library.rev + Library.remoteRev); else QueueFacts.forget() }

    shown: kept()
    options: [
        { name: "index", text: I18n.tr("Track number", I18n.rev) },
        { name: "composer", text: I18n.tr("Composer", I18n.rev) },
        { name: "genre", text: I18n.tr("Genre", I18n.rev) },
        { name: "label", text: I18n.tr("Label", I18n.rev) },
        { name: "year", text: I18n.tr("Year", I18n.rev) },
        { name: "source", text: I18n.tr("Source", I18n.rev) },
        { name: "rating", text: I18n.tr("Rating", I18n.rev) },
        { name: "quality", text: I18n.tr("Quality", I18n.rev) },
        { name: "format", text: I18n.tr("Format", I18n.rev) },
        { name: "bits", text: I18n.tr("Bit depth", I18n.rev) },
        { name: "rate", text: I18n.tr("Sample rate", I18n.rev) },
        { name: "favorite", text: I18n.tr("Favorite", I18n.rev) }
    ]
    onChosen: columns => { shown = columns; SettingsModel.keep("ui.queue.columns", JSON.stringify(columns)) }
    readonly property var asks: [queue, revision, wanted, Library.rev, Library.remoteRev]
    onAsksChanged: Qt.callLater(look)
    Component.onDestruction: QueueFacts.forget()
}
