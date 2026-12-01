import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// What a finished list can do, fixed under it while the list scrolls: save
// it, queue it or play it, and under that the conversation that corrects
// it. Create asks for the name and the description first; a list with a
// source's tracks saves as mixed.
Rectangle {
    id: footer
    // The plugin's status: {run, rows, saved, notice}.
    property var job: ({})
    property string folder: ""
    property bool busy: false
    property bool mixed: false
    signal command(string action, var payload)
    signal play(bool queueOnly)

    readonly property var run: job.run || ({})
    readonly property var rows: job.rows || []
    readonly property bool picks: run.mode === "songs" || run.mode === "albums"
    readonly property bool fromSources: rows.some(row => row.source !== "local")
    readonly property string target: fromSources || mixed ? "mixed" : "local"
    readonly property var saved: job.saved || null

    implicitHeight: body.implicitHeight + Metrics.gap16 * 2 // derived: padding above and below
    color: Theme.color.surfaceWindow
    Rectangle { width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }

    Column {
        id: body
        x: Metrics.contentX
        y: Metrics.gap16
        width: footer.width - Metrics.contentX * 2 // derived: padding on both sides
        spacing: Metrics.gap12

        Row {
            objectName: "slopSaved"
            visible: !!footer.saved
            spacing: Metrics.gap8
            Icon { glyph: Icons.circleCheck; size: Metrics.iconSm; color: Theme.color.statusPositive; anchors.verticalCenter: parent.verticalCenter }
            Text {
                text: I18n.trArgs("Saved in {}.", [footer.folder], I18n.rev) + ((footer.saved || {}).warning ? " " + footer.saved.warning : "")
                color: Theme.color.textPrimary
                font.pixelSize: Type.body
                anchors.verticalCenter: parent.verticalCenter
            }
            PillButton { kind: "ghost"; text: I18n.tr("Open the playlist", I18n.rev); visible: Number((footer.saved || {}).playlist) > 0; onClicked: Navigation.go("playlist", Number(footer.saved.playlist)) }
            PillButton { objectName: "slopNew"; glyph: Lucide.botPlus; iconFamily: Lucide.font; text: I18n.tr("New request", I18n.rev); onClicked: footer.command("reset", {}) }
        }

        Flow {
            visible: !footer.saved
            width: body.width
            spacing: Metrics.gap12
            Row {
                visible: !footer.picks
                spacing: Metrics.gap8
                Text { text: I18n.tr("Save as", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
                SegmentedControl {
                    objectName: "slopTarget"
                    options: [{ text: I18n.tr("Local playlist", I18n.rev), disabled: footer.fromSources, tip: I18n.tr("Some tracks come from your sources", I18n.rev) },
                        { text: I18n.tr("Mixed playlist", I18n.rev), disabled: !footer.fromSources && footer.rows.length === 0 }]
                    current: footer.target === "mixed" ? 1 : 0
                    onActivated: index => footer.mixed = index === 1
                }
                Text { text: I18n.trArgs("in {}", [footer.folder], I18n.rev); color: Theme.color.textTertiary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
            }
            Row {
                spacing: Metrics.gap8
                PillButton { objectName: "slopQueue"; glyph: Icons.playlistAdd; text: footer.picks ? I18n.tr("Add all to queue", I18n.rev) : I18n.tr("Add to queue", I18n.rev); enabled: footer.rows.length > 0; onClicked: footer.play(true) }
                PillButton { objectName: "slopPlay"; glyph: Icons.playerPlay; text: footer.picks ? I18n.tr("Play all", I18n.rev) : I18n.tr("Play now", I18n.rev); enabled: footer.rows.length > 0; onClicked: footer.play(false) }
                PillButton {
                    objectName: "slopRunAgain"
                    visible: footer.picks
                    kind: "ghost"
                    glyph: Icons.refresh
                    enabled: !footer.busy
                    text: I18n.tr("Run again", I18n.rev)
                    onClicked: footer.command("start", { mode: footer.run.mode, count: footer.run.count, from: footer.run.from, only_new: footer.run.only_new === true, prompt: footer.run.prompt })
                }
                PillButton {
                    objectName: "slopCreate"
                    visible: footer.run.mode !== "albums"
                    kind: "primary"
                    glyph: Icons.plus
                    enabled: !footer.busy && footer.rows.length > 0
                    text: footer.picks ? I18n.tr("Save as playlist", I18n.rev) : I18n.tr("Create playlist", I18n.rev)
                    onClicked: saving.ask(footer.run.title || "", footer.run.prompt || "")
                }
            }
        }

        RefineBox {
            width: Math.min(body.width, SlopTheme.column)
            corrections: footer.run.corrections || []
            notice: footer.job.notice || ""
            busy: footer.busy
            onRefine: text => footer.command("refine", { text: text })
        }
    }

    SaveDialog {
        id: saving
        folder: footer.folder
        onAccepted: (title, description) => footer.command("create", { target: footer.picks ? (footer.fromSources ? "mixed" : "local") : footer.target, title: title, description: description })
    }
}
