import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The head of a playlist before it exists: its name, what was asked, how
// long it runs and where its tracks came from, and what the model had in
// mind that is not here. Its tracks are the app's own track list under it,
// and what can be done with them is fixed at the bottom of the screen.
Column {
    id: review
    // The plugin's status: {run, rows, missing, totals}.
    property var job: ({})
    property bool busy: false
    property bool showMissing: false
    signal command(string action, var payload)

    readonly property var run: job.run || ({})
    readonly property var rows: job.rows || []
    readonly property var missing: job.missing || []
    readonly property bool fromSources: rows.some(row => row.source !== "local")
    readonly property bool refilled: rows.some(row => row.origin === "similar" || row.origin === "library")
    readonly property real minutes: rows.reduce((sum, row) => sum + (Number(row.duration_ms) || 0), 0) / 60000 // derived: milliseconds to minutes

    function length() {
        const hours = Math.floor(minutes / 60) // derived: minutes to hours
        return hours > 0 ? I18n.trArgs("{} h {} min", [hours, Math.round(minutes - hours * 60)], I18n.rev) : I18n.trArgs("{} min", [Math.round(minutes)], I18n.rev) // derived: what the hours leave
    }

    spacing: Metrics.gap8

    Text { text: I18n.tr("Review the playlist", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.row; font.weight: Type.semibold }
    Text {
        objectName: "slopTitle"
        width: review.width
        elide: Text.ElideRight
        text: review.run.title || ""
        color: Theme.color.textPrimary
        font.pixelSize: Type.section
        font.weight: Type.heading
    }
    Text {
        width: review.width
        wrapMode: Text.WordWrap
        text: I18n.trArgs("From “{}” · {}", [review.run.prompt || "", review.run.answered_by || review.run.model || ""], I18n.rev)
        color: Theme.color.textSecondary
        font.pixelSize: Type.body
    }
    Text {
        objectName: "slopTotals"
        width: review.width
        wrapMode: Text.WordWrap
        text: [I18n.trCount("{} track", "{} tracks", review.rows.length, I18n.rev), review.length(),
            review.fromSources ? I18n.tr("some from your sources", I18n.rev) : I18n.tr("all from your library", I18n.rev),
            I18n.trArgs("this run: {} tokens in, {} out", [Number((review.job.totals || {}).in || 0).toLocaleString(Qt.locale(), "f", 0), Number((review.job.totals || {}).out || 0).toLocaleString(Qt.locale(), "f", 0)], I18n.rev)].join(" · ")
        color: Theme.color.textTertiary
        font.pixelSize: Type.row
    }

    Flow {
        width: review.width
        spacing: Metrics.gap8
        PillButton {
            objectName: "slopAgainFill"
            visible: review.refilled
            kind: "ghost"
            glyph: Icons.refresh
            enabled: !review.busy
            text: I18n.tr("Ask again for the similar ones", I18n.rev)
            onClicked: review.command("again", {})
        }
        PillButton {
            objectName: "slopShowMissing"
            visible: review.missing.length > 0
            kind: "ghost"
            text: review.showMissing ? I18n.tr("Hide them", I18n.rev)
                : I18n.trCount("{} suggestion is not in your library or sources", "{} suggestions are not in your library or sources", review.missing.length, I18n.rev)
            onClicked: review.showMissing = !review.showMissing
        }
    }

    Column {
        objectName: "slopMissing"
        visible: review.showMissing
        width: review.width
        spacing: Metrics.gap4
        Text {
            width: review.width
            wrapMode: Text.WordWrap
            text: I18n.tr("The model suggested these and they were not found. They stay out of the playlist; the list is only so you know what it had in mind.", I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        Repeater {
            model: review.showMissing ? review.missing : []
            delegate: Text {
                required property var modelData
                width: review.width
                elide: Text.ElideRight
                text: modelData.title + " – " + modelData.artist
                color: Theme.color.textTertiary
                font.pixelSize: Type.row
            }
        }
    }
}
