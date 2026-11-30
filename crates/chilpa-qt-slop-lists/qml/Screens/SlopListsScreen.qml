import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.slop.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Patterns"
import "../Components"

// AI Lists: a playlist, songs or albums a model makes from the listener's
// request, from the library and the sources. The plugin runs the request;
// the screen reads its status only while it shows and something is under
// way (ADR-018), and the request goes on when the screen is left.
Flickable {
    id: page
    readonly property var doc: JSON.parse(SlopLists.snapshot || "{}")
    readonly property var options: doc.options || ({})
    readonly property var job: doc.state || ({})
    readonly property string phase: job.phase || "idle"
    readonly property bool loaded: options.connected !== undefined
    readonly property bool settled: ["idle", "review", "refused", "error"].indexOf(phase) >= 0
    readonly property bool working: !settled && phase !== ""
    readonly property string view: doc.installed === false ? "absent" : !loaded ? "loading" : options.connected !== true ? "connect"
        : phase === "review" ? (job.run && job.run.mode !== "playlist" ? "picks" : "review")
        : phase === "refused" || phase === "error" ? "state" : working ? "working" : "ask"

    function send(action, payload) { SlopLists.command(action, JSON.stringify(payload || {})) }

    Component.onCompleted: SlopLists.refresh()
    onVisibleChanged: if (visible) SlopLists.refresh()
    Timer {
        interval: Motion.poll
        repeat: true
        running: page.visible && (!page.loaded || page.doc.pending === true || page.working)
        onTriggered: SlopLists.refresh()
    }

    contentWidth: width
    contentHeight: column.implicitHeight + Metrics.contentTop + Metrics.contentBottom
    clip: true

    Column {
        id: column
        x: Metrics.contentX
        y: Metrics.contentTop
        width: page.width - Metrics.contentX * 2 // derived: padding on both sides
        spacing: Metrics.gap16

        ScreenHead {
            width: column.width
            title: I18n.tr("AI Lists", I18n.rev)
            Text {
                objectName: "slopModel"
                visible: page.options.connected === true
                text: page.options.model || ""
                color: Theme.color.textSecondary
                font.pixelSize: Type.row
            }
            PillButton { visible: page.options.connected === true; kind: "ghost"; text: I18n.tr("Change", I18n.rev); onClicked: Navigation.goKey("settings", "plugins") }
        }
        Text {
            width: column.width
            wrapMode: Text.WordWrap
            visible: page.view === "ask" || page.view === "connect"
            text: I18n.tr("Playlists and picks from a model you choose. Your library stays on this computer.", I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        Text {
            objectName: "slopError"
            visible: (page.doc.error || "") !== ""
            width: column.width
            wrapMode: Text.WordWrap
            text: page.doc.error || ""
            color: Theme.color.statusNegative
            font.pixelSize: Type.row
        }
        PillButton {
            objectName: "slopHome"
            visible: page.view === "review" || page.view === "picks"
            kind: "ghost"
            glyph: Icons.chevronLeft
            text: I18n.tr("New request", I18n.rev)
            onClicked: page.send("reset", {})
        }
        Text {
            visible: page.view === "absent"
            width: column.width
            wrapMode: Text.WordWrap
            text: I18n.tr("Install the AI Lists plugin in Settings › Plugins.", I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.body
        }

        ConnectSheet { visible: page.view === "connect"; width: column.width; options: page.options }

        Flow {
            visible: page.view === "ask"
            width: column.width
            spacing: Metrics.gap24
            AskPanel {
                id: ask
                width: Math.min(column.width, SlopTheme.column)
                options: page.options
                sources: page.doc.sources || []
                busy: page.doc.pending === true
                onStart: request => page.send("start", request)
                onHideExamples: page.send("examples", { show: false })
            }
            RecentList {
                width: column.width > SlopTheme.column + SlopTheme.side ? SlopTheme.side : Math.min(column.width, SlopTheme.column) // derived: beside the panel when both fit
                entries: page.options.recent || []
                sources: page.doc.sources || []
                onAgain: entry => { ask.fill(entry); page.send("start", ask.payload()) }
                onOpen: id => page.send("open", { id: id })
                onForget: id => page.send("forget", { id: id })
            }
        }

        WorkingPanel {
            visible: page.view === "working"
            width: Math.min(column.width, SlopTheme.column)
            job: page.job
            sources: page.doc.sources || []
            onCancel: page.send("cancel", {})
        }
        ShortCard {
            visible: page.view === "working" && page.phase === "short" && !!page.job.short
            width: Math.min(column.width, SlopTheme.column)
            gap: page.job.short || ({})
            busy: page.doc.pending === true
            onChoose: option => page.send("choose", { option: option })
        }

        ReviewPanel {
            visible: page.view === "review"
            width: column.width
            job: page.job
            folder: page.doc.folder || ""
            busy: page.doc.pending === true
            onCommand: (action, payload) => page.send(action, payload)
            onPlay: queueOnly => SlopLists.play(queueOnly)
        }
        RecommendView {
            visible: page.view === "picks"
            width: Math.min(column.width, SlopTheme.column)
            job: page.job
            folder: page.doc.folder || ""
            busy: page.doc.pending === true
            onCommand: (action, payload) => page.send(action, payload)
            onPlay: queueOnly => SlopLists.play(queueOnly)
        }
        StatesCard {
            visible: page.view === "state"
            width: Math.min(column.width, SlopTheme.column)
            job: page.job
            provider: page.options.provider_name || page.options.provider || ""
            onSuggest: text => { page.send("reset", {}); ask.fill({ mode: (page.job.run || {}).mode, count: (page.job.run || {}).count, from: (page.job.run || {}).from, prompt: text }) }
            onRetry: { const run = page.job.run || {}; page.send("start", { mode: run.mode, count: run.count, from: run.from, only_new: run.only_new === true, prompt: run.prompt }) }
            onBack: page.send("reset", {})
        }
    }
}
