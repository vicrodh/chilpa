import QtQuick
import QtQuick.Window
import QtQuick.Controls.Basic as Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.controls
import app.chilpa.playlists
import "qrc:/qt/qml/app/chilpa/controls/qml/Components" as Parts
import "qrc:/qt/qml/app/chilpa/controls/qml/Patterns" as Tools
import "../Components"
import "../Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Patterns"

Item {
    id: page
    // The queue shown; each queue keeps its own place.
    readonly property alias scrollView: list.rows
    readonly property string scrollScope: selectedQueue
    readonly property var document: ListenList.snapshot ? JSON.parse(ListenList.snapshot) : ({})
    property var visualizerFeed: null
    property Component scopeRenderer
    property bool visualizationsReady: false
    property string typed: ""
    property bool followPlaying: false
    property bool positioningList: false
    property int playingRow: -1
    // Room for the player beside the rows.
    readonly property bool wide: width >= Metrics.listenWide
    readonly property string selectedQueue: String(document.selected || "")
    readonly property bool playingSelected: document.active === document.selected && Player.playing && !Player.paused
    function cancelFollow() { followPlaying = false }
    function positionAt(row, mode) {
        if (row < 0 || row >= list.rows.count)
            return
        positioningList = true
        list.positionAt(row, mode)
        Qt.callLater(function() { page.positioningList = false })
    }
    function focusPlaying() {
        if (playingRow < 0)
            return
        followPlaying = true
        positionAt(playingRow, ListView.Center)
    }
    function goToTop() {
        cancelFollow()
        if (tracks.count > 0)
            positionAt(0, ListView.Beginning)
    }
    function refreshPlayingRow() {
        playingRow = tracks.playingRow()
        if (playingRow < 0) cancelFollow()
        if (followPlaying)
            Qt.callLater(function() { if (page.followPlaying) page.positionAt(page.playingRow, ListView.Center) })
    }
    onSelectedQueueChanged: cancelFollow()
    onDocumentChanged: Qt.callLater(refreshPlayingRow)
    // The footer and the clock it ends by, read on the same tick as the
    // queues and apart from them, so the clock does not reload the list.
    property var foot: ({})
    property real now: Date.now()
    function tick() {
        ListenList.refresh()
        Cast.refresh()
        strip.panel.refreshPath()
        page.now = Date.now()
        page.foot = JSON.parse(ListenList.footer() || "{}")
    }
    Component.onCompleted: tick()
    Timer { interval: Motion.listenRefresh; running: page.visible && (!page.Window.window || page.Window.window.visible && page.Window.window.visibility !== Window.Minimized); repeat: true; onTriggered: page.tick() }
    Parts.SleepTimer { id: sleep }
    QueueMergeDialog { id: merging; document: page.document }
    TrackListModel {
        id: tracks
        objectName: "queueTracks"
        kind: "listenlist"
        albumId: Number(page.document.selected || 0)
        key: page.typed
        filterRev: ListenList.revision + Library.remoteRev + Library.remoteArtRev
        playingPath: Player.path
        onCountChanged: Qt.callLater(page.refreshPlayingRow)
    }
    Connections {
        target: tracks
        function onModelReset() { Qt.callLater(page.refreshPlayingRow) }
    }
    Connections {
        target: Player
        function onPathChanged() { Qt.callLater(page.refreshPlayingRow) }
        function onQueueRevChanged() { Qt.callLater(page.refreshPlayingRow) }
        function onPlayingChanged() { Qt.callLater(page.refreshPlayingRow) }
    }
    ListenStrip {
        id: strip
        roomy: page.wide
        visualizerFeed: page.visualizerFeed
        scopeRenderer: page.scopeRenderer
        visualizationsReady: page.visualizationsReady
        lyrics: Component { Tools.LyricsPanel { closable: false } }
        x: Metrics.contentX
        y: Metrics.contentTop
        height: content.height
    }
    Item {
        id: content
        anchors.left: parent.left
        anchors.leftMargin: Metrics.contentX + (Metrics.listenArt + Metrics.heroGap) * strip.out
        anchors.right: parent.right
        anchors.rightMargin: Metrics.contentX
        anchors.top: parent.top
        anchors.topMargin: Metrics.contentTop
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Metrics.playerSpace + Metrics.playerBottom + Metrics.gap16
        Behavior on anchors.bottomMargin { NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
        IconButton {
            id: unfold
            objectName: "queuePanelShow"
            visible: page.wide && !strip.panel.open
            opacity: 1 - strip.out
            y: (Metrics.tabHeight - height) / 2
            glyph: Icons.layoutSidebarLeftExpand
            size: Metrics.button26
            tip: I18n.tr("Show what is playing", I18n.rev)
            onClicked: strip.panel.setOpen(true)
        }
        ListenBuffers {
            id: tabs
            anchors.top: parent.top
            x: page.wide ? (unfold.width + Metrics.gap8) * (1 - strip.out) : 0
            width: sheet.width - x
            document: page.document
        }
        // The tools end where the rows do, left of the viewport's buttons.
        Item {
            id: tools
            anchors.top: tabs.bottom
            anchors.topMargin: Metrics.gap8
            width: sheet.width
            readonly property bool wrapped: width < actions.width + Metrics.gap12 + Metrics.queueSearchMin + (ends.visible ? Metrics.gap12 + ends.implicitWidth : 0)
            height: wrapped ? actions.height + Metrics.gap8 + lookup.height : Math.max(actions.height, lookup.height)
            Row {
                id: actions
                anchors.left: parent.left
                anchors.top: parent.top
                spacing: Metrics.gap8
                PillButton {
                    text: page.playingSelected ? I18n.tr("Pause", I18n.rev) : I18n.tr("Play", I18n.rev)
                    glyph: page.playingSelected ? Icons.playerPauseFilled : Icons.playerPlayFilled
                    filled: true
                    enabled: tracks.count > 0 && !page.document.pending
                    onClicked: {
                        page.forceActiveFocus()
                        if (page.playingSelected) Player.toggle()
                        else ListenList.command("play", page.document.selected, "")
                    }
                }
                IconButton { objectName: "queueSavePlaylist"; glyph: Icons.playlistAdd; size: Metrics.button32; round: true; tip: I18n.tr("Save as playlist", I18n.rev); enabled: tracks.count > 0; onClicked: { page.forceActiveFocus(); AddToPlaylist.saveQueue(page.document.save_name || "", Number(page.selectedQueue)) } }
                IconButton { objectName: "queueMerge"; glyph: Icons.stack2; size: Metrics.button32; round: true; tip: I18n.tr("Combine queues", I18n.rev); enabled: (page.document.tabs || []).length > 1 && !page.document.pending; onClicked: merging.show() }
                IconButton { objectName: "clearQueue"; glyph: Icons.trash; size: Metrics.button32; round: true; tip: I18n.tr("Clear queue", I18n.rev); onClicked: ListenList.command("clear", page.document.selected, "") }
                IconButton { glyph: Lucide.undo2; iconFamily: Lucide.font; size: Metrics.button32; round: true; tip: I18n.tr("Undo queue edit", I18n.rev); enabled: page.document.undo || false; onClicked: ListenList.command("undo", "", "") }
                IconButton { objectName: "queuesTimer"; glyph: SourceGlyphs.clock; iconFamily: SourceGlyphs.font; size: Metrics.button32; round: true; tone: Controls.sleepLeft !== "" ? "accent" : "secondary"; tip: Controls.sleepLeft !== "" ? I18n.trArgs("Stops in {}", [Controls.sleepLeft], I18n.rev) : I18n.tr("Sleep timer", I18n.rev); onClicked: sleep.open() }
                QueueColumns { id: chooser; size: Metrics.button32; queue: page.selectedQueue; revision: page.document.revision || "" }
            }
            Row {
                id: lookup
                x: tools.wrapped ? 0 : tools.width - width
                y: tools.wrapped ? actions.height + Metrics.gap8 : 0
                spacing: Metrics.gap12
                QueueEnds {
                    id: ends
                    y: (find.height - height) / 2
                    visible: tracks.count > 0 && (page.foot.summary || "") !== ""
                    summary: page.foot.summary || ""
                    remaining: page.foot.left_ms || 0
                    now: page.now
                }
                SearchField {
                    id: find
                    objectName: "queueSearch"
                    width: Math.min(Metrics.screenSearch, Math.max(Metrics.queueSearchMin, tools.width - (tools.wrapped ? 0 : actions.width + Metrics.gap12) - (ends.visible ? ends.implicitWidth + Metrics.gap12 : 0)))
                    placeholder: I18n.tr("Search queue", I18n.rev)
                    onTextChanged: { page.typed = text; if (text !== "") page.cancelFollow() }
                }
            }
        }
        // More columns than fit scroll sideways, the header with its rows.
        Flickable {
            id: sheet
            objectName: "queueSheet"
            anchors.top: tools.bottom
            anchors.topMargin: Metrics.gap8
            anchors.bottom: parent.bottom
            width: parent.width - Metrics.queueActionRail
            contentWidth: Math.max(width, list.columns.minimumWidth)
            contentHeight: height
            flickableDirection: Flickable.HorizontalFlick
            boundsBehavior: Flickable.StopAtBounds
            interactive: contentWidth > width
            clip: true
            Basic.ScrollBar.horizontal: ViewportScrollBar { objectName: "queueHorizontalScrollbar"; policy: Basic.ScrollBar.AsNeeded; gutter: -Metrics.gap4; z: 2 }
            TrackList {
                id: list
                objectName: "queueList"
                width: sheet.contentWidth
                height: sheet.height
                model: tracks
                groupActionsEnabled: false
                reorderable: page.typed === ""
                columns.chosen: true
                optionalColumns: chooser.shown.concat(["art", "time"])
                columns.facts: chooser.facts
                visibleLeft: sheet.contentX
                visibleRight: sheet.contentX + sheet.width
                scrollGutter: Metrics.queueScrollGutter
                scrollbarOverlay: content
                scrollbarEdge: sheet.contentX + sheet.width
                onUserScrollStarted: page.cancelFollow()
            }
        }
        Connections {
            target: list.rows
            function onMovementStarted() {
                if (!page.positioningList) page.cancelFollow()
            }
        }
        QueueRailActions {
            anchors.right: parent.right
            anchors.rightMargin: -Metrics.queueActionInset
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Metrics.gap6
            z: 3
            following: page.followPlaying
            playing: page.playingRow >= 0
            filled: tracks.count > 0
            onFocusPlaying: page.focusPlaying()
            onBackToTop: page.goToTop()
        }
        Text {
            anchors.centerIn: sheet
            visible: tracks.count === 0
            width: sheet.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: I18n.tr("Add tracks from a track menu to this queue.", I18n.rev)
            color: Theme.color.textTertiary
            font.pointSize: Type.body
        }
    }
}
