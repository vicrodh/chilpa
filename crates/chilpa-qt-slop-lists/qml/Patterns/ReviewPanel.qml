import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// The playlist before it exists: every track with where it came from, and
// what the model had in mind that is not here. Nothing is written until
// Create, which asks for the name and the description first; a list with a
// source's tracks saves as mixed.
Column {
    id: review
    // The plugin's status: {run, rows, missing, totals}.
    property var job: ({})
    property string folder: ""
    property bool busy: false
    property int tab: 0
    property bool mixed: false
    signal command(string action, var payload)
    signal play(bool queueOnly)

    readonly property var run: job.run || ({})
    readonly property var rows: job.rows || []
    readonly property var missing: job.missing || []
    readonly property bool fromSources: rows.some(row => row.source !== "local")
    readonly property bool refilled: rows.some(row => row.origin === "similar" || row.origin === "library")
    readonly property string target: fromSources || mixed ? "mixed" : "local"
    readonly property real minutes: rows.reduce((sum, row) => sum + (Number(row.duration_ms) || 0), 0) / 60000 // derived: milliseconds to minutes

    function length() {
        const hours = Math.floor(minutes / 60) // derived: minutes to hours
        return hours > 0 ? I18n.trArgs("{} h {} min", [hours, Math.round(minutes - hours * 60)], I18n.rev) : I18n.trArgs("{} min", [Math.round(minutes)], I18n.rev) // derived: what the hours leave
    }

    spacing: Metrics.gap16

    Column {
        width: review.width
        spacing: Metrics.gap6
        Text { text: I18n.tr("Review the playlist", I18n.rev); color: Theme.color.textPrimary; font.pixelSize: Type.section; font.weight: Type.heading }
        Text {
            objectName: "slopTitle"
            width: review.width
            elide: Text.ElideRight
            text: review.run.title || ""
            color: Theme.color.textPrimary
            font.pixelSize: Type.body
            font.weight: Type.semibold
        }
        Text {
            width: review.width
            wrapMode: Text.WordWrap
            text: I18n.trArgs("From “{}” · {}", [review.run.prompt || "", review.run.answered_by || review.run.model || ""], I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.small
        }
        Text {
            objectName: "slopTotals"
            width: review.width
            wrapMode: Text.WordWrap
            text: [I18n.trCount("{} track", "{} tracks", review.rows.length, I18n.rev), review.length(),
                review.fromSources ? I18n.tr("some from your sources", I18n.rev) : I18n.tr("all from your library", I18n.rev),
                I18n.trArgs("this run: {} tokens in, {} out", [Number((review.job.totals || {}).in || 0).toLocaleString(Qt.locale(), "f", 0), Number((review.job.totals || {}).out || 0).toLocaleString(Qt.locale(), "f", 0)], I18n.rev)].join(" · ")
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
        }
    }

    Row {
        spacing: Metrics.gap12
        SegmentedControl {
            objectName: "slopTabs"
            options: [{ text: I18n.tr("In the list", I18n.rev), count: review.rows.length }, { text: I18n.tr("Not in your library", I18n.rev), count: review.missing.length }]
            current: review.tab
            onActivated: index => review.tab = index
        }
        PillButton {
            objectName: "slopAgainFill"
            visible: review.refilled && review.tab === 0
            kind: "ghost"
            glyph: Icons.refresh
            enabled: !review.busy
            text: I18n.tr("Ask again for the similar ones", I18n.rev)
            onClicked: review.command("again", {})
        }
    }

    Column {
        visible: review.tab === 0
        width: review.width
        Repeater {
            model: review.rows
            delegate: ReviewRow {
                required property var modelData
                required property int index
                objectName: "slopRow" + index
                width: review.width
                entry: modelData
                place: index
                last: review.rows.length - 1
                onRemove: review.command("remove", { row: index })
                onMove: to => review.command("move", { row: index, to: to })
            }
        }
    }

    Column {
        visible: review.tab === 1
        width: review.width
        spacing: Metrics.gap6
        Text {
            width: review.width
            wrapMode: Text.WordWrap
            text: I18n.tr("The model suggested these and you don't have them. They stay out of the playlist; the list is only so you know what it had in mind.", I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        Repeater {
            model: review.missing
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

    Row {
        objectName: "slopSaved"
        visible: !!review.job.saved
        spacing: Metrics.gap8
        Icon { glyph: Icons.circleCheck; size: Metrics.iconSm; color: Theme.color.statusPositive; anchors.verticalCenter: parent.verticalCenter }
        Text {
            text: I18n.trArgs("Saved in {}.", [review.folder], I18n.rev) + ((review.job.saved || {}).warning ? " " + review.job.saved.warning : "")
            color: Theme.color.textPrimary
            font.pixelSize: Type.row
            anchors.verticalCenter: parent.verticalCenter
        }
        PillButton { kind: "ghost"; text: I18n.tr("Open the playlist", I18n.rev); visible: Number((review.job.saved || {}).playlist) > 0; onClicked: Navigation.go("playlist", Number(review.job.saved.playlist)) }
        PillButton { objectName: "slopNew"; kind: "ghost"; text: I18n.tr("New request", I18n.rev); onClicked: review.command("reset", {}) }
    }

    Flow {
        visible: !review.job.saved
        width: review.width
        spacing: Metrics.gap12
        Row {
            spacing: Metrics.gap8
            Text { text: I18n.tr("Save as", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
            SegmentedControl {
                objectName: "slopTarget"
                options: [{ text: I18n.tr("Local playlist", I18n.rev), disabled: review.fromSources, tip: I18n.tr("Some tracks come from your sources", I18n.rev) },
                    { text: I18n.tr("Mixed playlist", I18n.rev), disabled: !review.fromSources && review.rows.length === 0 }]
                current: review.target === "mixed" ? 1 : 0
                onActivated: index => review.mixed = index === 1
            }
            Text { text: I18n.trArgs("in {}", [review.folder], I18n.rev); color: Theme.color.textTertiary; font.pixelSize: Type.small; anchors.verticalCenter: parent.verticalCenter }
        }
        Row {
            spacing: Metrics.gap8
            PillButton { objectName: "slopQueue"; glyph: Icons.playlistAdd; text: I18n.tr("Add to queue", I18n.rev); enabled: review.rows.length > 0; onClicked: review.play(true) }
            PillButton { objectName: "slopPlay"; glyph: Icons.playerPlay; text: I18n.tr("Play now", I18n.rev); enabled: review.rows.length > 0; onClicked: review.play(false) }
            PillButton {
                objectName: "slopCreate"
                kind: "primary"
                glyph: Icons.plus
                enabled: !review.busy && review.rows.length > 0
                text: I18n.tr("Create playlist", I18n.rev)
                onClicked: saving.ask(review.run.title || "", review.run.prompt || "")
            }
        }
    }

    SaveDialog {
        id: saving
        folder: review.folder
        onAccepted: (title, description) => review.command("create", { target: review.target, title: title, description: description })
    }
}
