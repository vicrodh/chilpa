import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A request under way: what it asked, how many are in, and each step as it
// happens. The step under way turns and counts its seconds, since a model
// can think for half a minute; a finished one says what it found, its
// tokens and its time. The request goes on in the plugin when the screen is
// left; nothing is created until the listener says so.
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
    // Before the plugin writes its first step, the request is on its way.
    readonly property var steps: (job.steps || []).length > 0 ? job.steps : [{ kind: "send", done: false }]
    readonly property bool turning: steps.some(step => step.done !== true)
    // The clock the seconds of a step under way are counted with, ticking
    // only while one shows.
    property double now: Date.now()
    Timer { interval: Motion.refresh; repeat: true; triggeredOnStart: true; running: working.visible && working.turning; onTriggered: working.now = Date.now() }

    function name(id) { return (sources.find(source => source.id === id) || { name: id }).name }
    // The sources a request searches, by name; Any of my sources is all of them.
    function searched(from) {
        if (!from || from.kind === "library") return ""
        if (from.kind === "any") return sources.map(source => source.name).join(", ")
        return (from.kind === "sources" ? from.sources || [] : [from.source || ""]).map(name).join(", ")
    }
    function where(from) {
        if (!from || from.kind === "library") return I18n.tr("My library", I18n.rev)
        if (from.kind === "any") return I18n.tr("Any of my sources", I18n.rev)
        return (from.library ? [I18n.tr("My library", I18n.rev)] : []).concat([searched(from)]).join(", ")
    }
    function heading(step) {
        const done = step.done === true
        const library = run.from && run.from.kind === "library"
        if (step.kind === "send") return I18n.trArgs("Sending your request to {}", [working.model], I18n.rev)
        if (step.kind === "ask") return done ? I18n.trArgs("Asked {} for {}", [working.model, step.asked], I18n.rev) : I18n.trArgs("Asking {} for {}", [working.model, step.asked], I18n.rev)
        if (step.kind === "match") return library ? (done ? I18n.tr("Looked them up in your library", I18n.rev) : I18n.tr("Looking them up in your library", I18n.rev))
            : (done ? I18n.tr("Looked them up in your sources", I18n.rev) : I18n.tr("Looking them up in your sources", I18n.rev))
        if (step.kind === "round") return done ? I18n.trArgs("Asked for replacements, round {}", [step.n], I18n.rev) : I18n.trArgs("Asking for replacements, round {}", [step.n], I18n.rev)
        if (step.kind === "similar") return I18n.tr("Filled with tracks that sound alike, on this computer", I18n.rev)
        if (step.kind === "pick") return done ? I18n.tr("The model picked from your library", I18n.rev) : I18n.tr("The model is picking from your library", I18n.rev)
        if (step.kind === "refine") return done ? I18n.tr("Fixed the list", I18n.rev) : I18n.tr("Fixing the list", I18n.rev)
        if (step.kind === "catalog") return done ? I18n.trArgs("Searched {} and the model picked from what they had", [searched(run.from)], I18n.rev)
            : I18n.trArgs("Searching {}", [searched(run.from)], I18n.rev)
        return done ? I18n.tr("Searched your plugins", I18n.rev) : I18n.tr("Searching your plugins", I18n.rev)
    }
    function found(step) {
        if (step.done !== true) return ""
        const failed = Number(step.failed) > 0 ? " · " + I18n.trCount("{} search failed", "{} searches failed", Number(step.failed), I18n.rev) : ""
        if (step.kind === "ask") return understood(step.scope)
        if (step.kind === "refine") return I18n.trArgs("{} taken out, {} brought in", [Number(step.removed) || 0, Number(step.found) || 0], I18n.rev) + failed
        if (step.kind === "pick" || step.kind === "catalog") return I18n.trArgs("{} of the {} tracks it was sent", [step.found, step.asked], I18n.rev) + failed
        return I18n.trArgs("{} of {} found", [step.found, step.asked], I18n.rev) + failed
    }
    function understood(scope) {
        if (!scope) return ""
        const parts = [(scope.genres || []).concat(scope.artists || []).slice(0, SlopTheme.recentShown).join(", ")]
        if (scope.from || scope.to) parts.push((scope.from || "") + "–" + (scope.to || ""))
        const text = parts.filter(part => part !== "").join(" · ")
        return text === "" ? "" : I18n.trArgs("It understood: {}", [text], I18n.rev)
    }
    function seconds(value) {
        return I18n.trArgs("{} s", [value.toLocaleString(Qt.locale(), "f", value < 10 ? 1 : 0)], I18n.rev) // derived: tenths only while they matter
    }
    function cost(step) {
        if (step.done !== true) return Number(step.since) > 0 ? seconds(Math.max(0, working.now - Number(step.since)) / 1000) : "" // derived: milliseconds to seconds
        const time = seconds((Number(step.ms) || 0) / 1000) // derived: milliseconds to seconds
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
                text: job.phase === "refining" ? I18n.tr("Fixing the list", I18n.rev)
                    : run.mode === "songs" ? I18n.tr("Finding songs", I18n.rev) : run.mode === "albums" ? I18n.tr("Finding albums", I18n.rev) : I18n.tr("Making the playlist", I18n.rev)
                color: Theme.color.textPrimary
                font.pixelSize: Type.section
                font.weight: Type.heading
            }
            Text {
                width: parent.width
                elide: Text.ElideRight
                text: I18n.trArgs("“{}”", [run.prompt || ""], I18n.rev)
                color: Theme.color.textSecondary
                font.pixelSize: Type.body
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
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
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

    Column {
        width: working.width
        spacing: Metrics.gap12
        Repeater {
            model: working.steps
            delegate: Row {
                id: line
                required property var modelData
                required property int index
                objectName: "slopStep" + index
                width: working.width
                spacing: Metrics.gap12
                Item {
                    width: SlopTheme.stepMark
                    height: SlopTheme.stepMark
                    Icon { anchors.centerIn: parent; visible: line.modelData.done === true; glyph: Icons.circleCheck; size: Metrics.iconSm; color: Theme.color.statusPositive }
                    BusyMark { objectName: "slopStepBusy"; anchors.centerIn: parent; size: Metrics.iconSm; color: Theme.color.accent; visible: line.modelData.done !== true; active: visible && working.visible; clock: Pulse }
                }
                Column {
                    width: working.width - SlopTheme.stepMark - Metrics.gap12 // derived: what the mark leaves
                    spacing: Metrics.gap2
                    Text { objectName: "slopStepHeading"; width: parent.width; wrapMode: Text.WordWrap; text: working.heading(line.modelData); color: Theme.color.textPrimary; font.pixelSize: Type.body; font.weight: Type.medium }
                    Text { width: parent.width; wrapMode: Text.WordWrap; visible: text !== ""; text: working.found(line.modelData); color: Theme.color.textSecondary; font.pixelSize: Type.row }
                    Text { objectName: "slopStepTime"; visible: text !== ""; text: working.cost(line.modelData); color: Theme.color.textTertiary; font.pixelSize: Type.small; font.features: { "tnum": 1 } }
                }
            }
        }
    }

    Text {
        width: working.width
        wrapMode: Text.WordWrap
        text: I18n.tr("Nothing is created until you say so.", I18n.rev)
        color: Theme.color.textTertiary
        font.pixelSize: Type.row
    }
}
