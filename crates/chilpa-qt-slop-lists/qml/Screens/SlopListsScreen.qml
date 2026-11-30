import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.slop.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Theme"
import "../Patterns"
import "../Components"

// AI Lists: a playlist, songs or albums a model makes from the listener's
// request, from the library and the sources. The plugin runs the request;
// the screen reads its status only while it shows and something is under
// way (ADR-018), and the request goes on when the screen is left. A finished
// playlist is the app's own track list, played from any row, with what can
// be done with it fixed at the bottom while it scrolls.
Item {
    id: page
    clip: true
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
    readonly property var scrollView: view === "review" ? list.rows : flick

    function send(action, payload) { SlopLists.command(action, JSON.stringify(payload || {})) }

    Component.onCompleted: SlopLists.refresh()
    onVisibleChanged: if (visible) SlopLists.refresh()
    Timer {
        objectName: "slopPoll"
        interval: Motion.poll
        repeat: true
        running: page.visible && (!page.loaded || page.doc.pending === true || page.doc.reading === true || page.working)
        onTriggered: SlopLists.refresh()
    }

    Flickable {
        id: flick
        visible: page.view !== "review"
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.visible ? footer.top : parent.bottom }
        contentWidth: width
        contentHeight: column.implicitHeight + Metrics.contentTop + Metrics.contentBottom
        clip: true

        Column {
            id: column
            x: Metrics.contentX
            y: Metrics.contentTop
            width: flick.width - Metrics.contentX * 2 // derived: padding on both sides
            spacing: Metrics.gap16

            SlopHead {
                width: column.width
                doc: page.doc
                // A request just sent is still "idle" until the plugin answers.
                choosing: page.view === "ask" && page.doc.pending !== true
                back: page.view === "picks"
                backName: "slopPicksHome"
                onReset: page.send("reset", {})
                onModel: model => page.send("model", { model: model })
            }
            Text {
                width: column.width
                wrapMode: Text.WordWrap
                visible: page.view === "ask" || page.view === "connect"
                text: I18n.tr("Playlists and picks from a model you choose. Your library stays on this computer.", I18n.rev)
                color: Theme.color.textSecondary
                font.pixelSize: Type.body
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
                    onClearAll: clearing.open()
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
            RecommendView {
                visible: page.view === "picks"
                width: Math.min(column.width, SlopTheme.column)
                job: page.job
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

    // The playlist under review, as every track list of the app: it plays
    // from any row, and a row goes out from its end or its menu and moves by
    // dragging. The facade shows each edit at once, so the columns stay put
    // while the plugin answers.
    TrackListModel {
        id: tracks
        objectName: "slopTracks"
        kind: page.view === "review" ? "slopLists" : ""
        filterRev: page.doc.rows_rev || 0
        playingPath: Player.path
    }
    // A row taken out or moved acts through the list's model, not through
    // this screen: when the rows change, the screen reads its document at
    // once, and its timer follows the command from there.
    function reread() { SlopLists.refresh() }
    Connections {
        target: tracks
        function onRowsRemoved() { Qt.callLater(page.reread) }
        function onRowsInserted() { Qt.callLater(page.reread) }
        function onModelReset() { Qt.callLater(page.reread) }
    }
    TrackList {
        id: list
        objectName: "slopTrackList"
        visible: page.view === "review"
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.top }
        anchors.leftMargin: Metrics.contentX
        anchors.rightMargin: Metrics.contentX
        scrollbarOverlay: page
        scrollbarEdge: page.width - Metrics.contentX - Metrics.gap12
        scrollGutter: 0
        introHeight: reviewHead.y + reviewHead.height + Metrics.gap16
        bottomInset: Metrics.gap16
        header: tracks.count > 0
        model: tracks
        sortable: false
        reorderable: true
        removable: true
    }
    Column {
        id: reviewHead
        parent: list.rows.headerItem || page
        visible: page.view === "review"
        y: Metrics.contentTop
        width: list.width
        spacing: Metrics.gap16
        SlopHead { width: reviewHead.width; doc: page.doc; back: true; onReset: page.send("reset", {}) }
        ReviewPanel { width: reviewHead.width; job: page.job; busy: page.doc.pending === true; onCommand: (action, payload) => page.send(action, payload) }
    }

    ListFooter {
        id: footer
        objectName: "slopFooter"
        visible: page.view === "review" || page.view === "picks"
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        // Above a floating player, as tall as it stands, with its gap below
        // and one between; a docked player has its own room already.
        anchors.bottomMargin: Metrics.playerSpace > 0 ? Metrics.playerSpace + Metrics.playerBottom * 2 : 0 // derived: the bar, its gap below and the gap between
        Behavior on anchors.bottomMargin { NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
        job: page.job
        folder: page.doc.folder || ""
        busy: page.doc.pending === true
        onCommand: (action, payload) => page.send(action, payload)
        onPlay: queueOnly => SlopLists.play(queueOnly)
    }

    ConfirmationDialog {
        id: clearing
        objectName: "slopClearConfirmation"
        title: I18n.tr("Clear the history?", I18n.rev)
        message: I18n.tr("Every request in Recent goes, with the lists it kept. Saved playlists stay.", I18n.rev)
        destructive: true
        confirmText: I18n.tr("Clear", I18n.rev)
        onConfirmed: page.send("forget", { all: true })
    }
}
