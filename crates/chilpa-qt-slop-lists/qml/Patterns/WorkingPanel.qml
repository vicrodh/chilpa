import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A request under way: what it asked, how many are in, and each step with
// what it found, its tokens and its time. The request goes on in the
// plugin when the screen is left; nothing is created until the listener
// says so.
Column {
    id: working
    // The plugin's status: {phase, run, steps, rows, totals}.
    property var job: ({})
    // The sources a request may come from: [{id, name}].
    property var sources: []
    signal cancel()

    readonly property var run: job.run || ({})
    readonly property var rows: job.rows || []
    readonly property string model: run.answered_by || run.model || ""

    function where(from) {
        if (!from || from.kind === "library") return I18n.tr("My library", I18n.rev)
        if (from.kind === "any") return I18n.tr("Any of my sources", I18n.rev)
        const name = id => (sources.find(source => source.id === id) || { name: id }).name
        const ids = from.kind === "sources" ? from.sources || [] : [from.source || ""]
        return (from.library ? [I18n.tr("My library", I18n.rev)] : []).concat(ids.map(name)).join(", ")
    }
    function heading(step) {
        if (step.kind === "ask") return I18n.trArgs("Asked {} for {}", [working.model, step.asked], I18n.rev)
        if (step.kind === "match") return run.from && run.from.kind === "library" ? I18n.tr("Looked them up in your library", I18n.rev) : I18n.tr("Looked them up in your sources", I18n.rev)
        if (step.kind === "round") return I18n.trArgs("Asked for replacements, round {}", [step.n], I18n.rev)
        if (step.kind === "similar") return I18n.tr("Filled with tracks that sound alike, on this computer", I18n.rev)
        if (step.kind === "pick") return I18n.tr("The model picked from your library", I18n.rev)
        return I18n.tr("Searched your plugins", I18n.rev)
    }
    function found(step) {
        if (step.kind === "ask") return understood(step.scope)
        if (step.kind === "pick") return I18n.trArgs("{} of the {} tracks it was sent", [step.found, step.asked], I18n.rev)
        return I18n.trArgs("{} of {} found", [step.found, step.asked], I18n.rev)
    }
    function understood(scope) {
        if (!scope) return ""
        const parts = [(scope.genres || []).concat(scope.artists || []).slice(0, SlopTheme.recentShown).join(", ")]
        if (scope.from || scope.to) parts.push((scope.from || "") + "–" + (scope.to || ""))
        const text = parts.filter(part => part !== "").join(" · ")
        return text === "" ? "" : I18n.trArgs("It understood: {}", [text], I18n.rev)
    }
    function cost(step) {
        const seconds = (Number(step.ms) || 0) / 1000 // derived: milliseconds to seconds
        const time = I18n.trArgs("{} s", [seconds.toLocaleString(Qt.locale(), "f", 1)], I18n.rev)
        return step.in > 0 || step.out > 0 ? I18n.trArgs("{} tokens in · {} out · {}", [Number(step.in).toLocaleString(Qt.locale(), "f", 0), Number(step.out).toLocaleString(Qt.locale(), "f", 0), time], I18n.rev) : time
    }

    spacing: Metrics.gap16

    Row {
        width: working.width
        spacing: Metrics.gap12
        Column {
            width: working.width - stop.width - Metrics.gap12 // derived: what the button leaves
            spacing: Metrics.gap4
            Text {
                text: run.mode === "songs" ? I18n.tr("Finding songs", I18n.rev) : run.mode === "albums" ? I18n.tr("Finding albums", I18n.rev) : I18n.tr("Making the playlist", I18n.rev)
                color: Theme.color.textPrimary
                font.pixelSize: Type.section
                font.weight: Type.heading
            }
            Text {
                width: parent.width
                elide: Text.ElideRight
                text: I18n.trArgs("“{}”", [run.prompt || ""], I18n.rev)
                color: Theme.color.textSecondary
                font.pixelSize: Type.row
            }
        }
        PillButton { id: stop; objectName: "slopCancel"; text: I18n.tr("Cancel", I18n.rev); visible: job.phase !== "short"; onClicked: working.cancel() }
    }

    Row {
        spacing: Metrics.gap12
        Text {
            objectName: "slopProgress"
            text: I18n.trArgs("{} of {}", [working.rows.length, run.count || 0], I18n.rev)
            color: Theme.color.textPrimary
            font.pixelSize: Type.heroTitle
            font.weight: Type.semibold
            font.features: { "tnum": 1 }
        }
        Text {
            text: working.where(run.from) + " · " + I18n.tr("Leaving this screen does not stop it.", I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
            anchors.verticalCenter: parent.verticalCenter
        }
    }

    Rectangle {
        width: working.width
        height: SlopTheme.bar
        radius: SlopTheme.bar / 2 // derived: round ends
        color: Theme.color.fillField
        Rectangle {
            width: parent.width * Math.min(1, working.rows.length / Math.max(1, run.count || 1))
            height: parent.height
            radius: parent.radius
            color: Theme.color.accent
        }
    }

    Repeater {
        model: working.job.steps || []
        delegate: Row {
            id: line
            required property var modelData
            width: working.width
            spacing: Metrics.gap12
            Item {
                width: SlopTheme.stepMark
                height: SlopTheme.stepMark
                Icon { anchors.centerIn: parent; visible: line.modelData.done === true; glyph: Icons.circleCheck; size: Metrics.iconSm; color: Theme.color.statusPositive }
                BusyMark { anchors.centerIn: parent; visible: line.modelData.done !== true; active: visible && working.visible; clock: Pulse }
            }
            Column {
                width: working.width - SlopTheme.stepMark - Metrics.gap12 // derived: what the mark leaves
                spacing: Metrics.gap2
                Text { width: parent.width; wrapMode: Text.WordWrap; text: working.heading(line.modelData); color: Theme.color.textPrimary; font.pixelSize: Type.row; font.weight: Type.medium }
                Text { width: parent.width; wrapMode: Text.WordWrap; visible: text !== ""; text: line.modelData.done === true ? working.found(line.modelData) : ""; color: Theme.color.textSecondary; font.pixelSize: Type.small }
                Text { visible: line.modelData.done === true; text: working.cost(line.modelData); color: Theme.color.textTertiary; font.pixelSize: Type.micro; font.features: { "tnum": 1 } }
            }
        }
    }

    Text {
        width: working.width
        wrapMode: Text.WordWrap
        text: I18n.tr("Nothing is created until you say so.", I18n.rev)
        color: Theme.color.textTertiary
        font.pixelSize: Type.small
    }
}
