import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// Songs or albums the model recommends, each with why it fits and where it
// is: in the library or on a source. Songs save as a playlist; both play
// or go to the queue whole.
Column {
    id: picks
    // The plugin's status: {run, rows, missing, totals, saved}.
    property var job: ({})
    property bool busy: false
    property string folder: ""
    property bool showMissing: false
    signal command(string action, var payload)
    signal play(bool queueOnly)

    readonly property var run: job.run || ({})
    readonly property bool albums: run.mode === "albums"
    readonly property var rows: job.rows || []
    readonly property var missing: job.missing || []
    readonly property var totals: job.totals || ({})
    readonly property bool fromSources: rows.some(row => row.source !== "local")

    spacing: Metrics.gap16

    Column {
        width: picks.width
        spacing: Metrics.gap6
        Text { text: picks.albums ? I18n.tr("Recommended albums", I18n.rev) : I18n.tr("Recommended songs", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.small; font.weight: Type.semibold }
        Text { objectName: "slopPicksTitle"; width: picks.width; elide: Text.ElideRight; text: picks.run.title || ""; color: Theme.color.textPrimary; font.pixelSize: Type.section; font.weight: Type.heading }
        Text {
            width: picks.width
            wrapMode: Text.WordWrap
            text: I18n.trArgs("From “{}” · {} · {} tokens in, {} out", [picks.run.prompt || "", picks.run.answered_by || picks.run.model || "",
                Number(picks.totals.in || 0).toLocaleString(Qt.locale(), "f", 0), Number(picks.totals.out || 0).toLocaleString(Qt.locale(), "f", 0)], I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
        }
    }

    Flow {
        width: picks.width
        spacing: Metrics.gap8
        PillButton {
            objectName: "slopSavePicks"
            visible: !picks.albums && !picks.job.saved
            kind: "primary"
            glyph: Icons.plus
            enabled: !picks.busy && picks.rows.length > 0
            text: I18n.tr("Save as playlist", I18n.rev)
            onClicked: saving.ask(picks.run.title || "", picks.run.prompt || "")
        }
        PillButton { objectName: "slopQueueAll"; glyph: Icons.playlistAdd; text: I18n.tr("Add all to queue", I18n.rev); enabled: picks.rows.length > 0; onClicked: picks.play(true) }
        PillButton { objectName: "slopPlayAll"; glyph: Icons.playerPlay; text: I18n.tr("Play all", I18n.rev); enabled: picks.rows.length > 0; onClicked: picks.play(false) }
        PillButton { objectName: "slopRunAgain"; kind: "ghost"; glyph: Icons.refresh; text: I18n.tr("Run again", I18n.rev); enabled: !picks.busy; onClicked: picks.command("start", { mode: picks.run.mode, count: picks.run.count, from: picks.run.from, only_new: picks.run.only_new === true, prompt: picks.run.prompt }) }
        PillButton { kind: "ghost"; text: I18n.tr("New request", I18n.rev); onClicked: picks.command("reset", {}) }
    }

    Text {
        visible: !!picks.job.saved
        text: I18n.tr("Saved as a playlist.", I18n.rev)
        color: Theme.color.statusPositive
        font.pixelSize: Type.row
    }

    Repeater {
        model: picks.rows
        delegate: Row {
            id: pick
            required property var modelData
            required property int index
            objectName: "slopPick" + index
            width: picks.width
            spacing: Metrics.gap12
            Rectangle {
                width: SlopTheme.cover
                height: SlopTheme.cover
                radius: Metrics.radiusArtSmall
                color: Theme.color.fillField
                Icon { anchors.centerIn: parent; glyph: picks.albums ? Icons.disc : Icons.music; size: Metrics.iconMd; color: Theme.color.textTertiary }
            }
            Column {
                width: picks.width - SlopTheme.cover - Metrics.gap12 // derived: what the cover leaves
                spacing: Metrics.gap2
                anchors.verticalCenter: parent.verticalCenter
                Text { width: parent.width; elide: Text.ElideRight; text: pick.modelData.title || ""; color: Theme.color.textPrimary; font.pixelSize: Type.row; font.weight: Type.semibold }
                Text {
                    width: parent.width
                    elide: Text.ElideRight
                    text: [pick.modelData.artist, pick.modelData.year, pick.modelData.source === "local" ? I18n.tr("In your library", I18n.rev) : I18n.trArgs("On {}", [pick.modelData.from_label || ""], I18n.rev)]
                        .filter(part => part !== undefined && part !== null && part !== "").join(" · ")
                    color: Theme.color.textSecondary
                    font.pixelSize: Type.small
                }
                Text { width: parent.width; wrapMode: Text.WordWrap; visible: text !== ""; text: pick.modelData.why || ""; color: Theme.color.textTertiary; font.pixelSize: Type.small }
            }
        }
    }

    Row {
        visible: picks.missing.length > 0
        spacing: Metrics.gap8
        Text {
            text: I18n.trCount("{} suggestion was not found, so the model was asked for another.", "{} suggestions were not found, so the model was asked for others.", picks.missing.length, I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
            anchors.verticalCenter: parent.verticalCenter
        }
        PillButton { kind: "ghost"; text: picks.showMissing ? I18n.tr("Hide them", I18n.rev) : I18n.tr("Show them", I18n.rev); onClicked: picks.showMissing = !picks.showMissing }
    }
    Repeater {
        model: picks.showMissing ? picks.missing : []
        delegate: Text {
            required property var modelData
            width: picks.width
            elide: Text.ElideRight
            text: modelData.title + " – " + modelData.artist
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
        }
    }

    SaveDialog {
        id: saving
        folder: picks.folder
        onAccepted: (title, description) => picks.command("create", { target: picks.fromSources ? "mixed" : "local", title: title, description: description })
    }
}
