import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.controls
import app.chilpa.playlists
import "../Components" as Parts
import "qrc:/qt/qml/app/chilpa/controls/qml/Components" as Timers
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// The active queue drives local playback, casting and ListenList.
Item {
    id: panel

    signal closed()
    Timer { interval: Motion.listenRefresh; running: panel.visible; repeat: true; onTriggered: ListenList.refresh() }

    TrackListModel {
        id: queue
        kind: "queue"
        filterRev: Player.queueRev + ListenList.revision + Library.remoteRev + Library.remoteArtRev
        playingPath: Player.path
    }

    PanelHeader {
        id: head
        width: parent.width
        title: I18n.tr("Queue", I18n.rev)
        detail: queue.summary

        IconButton {
            tip: I18n.tr("Open ListenList", I18n.rev)
            glyph: Icons.listDetails
            size: Metrics.button26
            onClicked: Navigation.go("listenlist", 0)
        }
        IconButton {
            tip: I18n.tr("Close", I18n.rev)
            glyph: Icons.x
            size: Metrics.button26
            onClicked: panel.closed()
        }
    }

    MotionListView {
        id: list
        objectName: "queuePanelList"
        anchors.top: head.bottom
        anchors.bottom: foot.top
        width: parent.width
        clip: true
        model: queue
        reuseItems: true
        // Off the screen a current row and a pooled one stay alive: the playing mark would move there (QBZ).
        currentIndex: -1
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8;}

        // The playing row comes first, so its section is the first one.
        section.property: "playing"
        section.delegate: Text {
            required property string section
            width: ListView.view.width
            height: Metrics.queueSection
            leftPadding: Metrics.gap12
            verticalAlignment: Text.AlignVCenter
            text: section === "true" ? I18n.tr("Now playing", I18n.rev) : I18n.tr("Up next", I18n.rev)
            font.pointSize: Type.label
            color: Theme.color.textTertiary
        }

        delegate: QueueRow {
            width: ListView.view.width - Metrics.gap8
            x: Metrics.gap4
            reorderable: queue.key === ""
            ListView.onPooled: visible = false; ListView.onReused: visible = true
            onPlay: queue.play(index)
            // `menu` here is the row's own signal: the panel's menu has its own name.
            onMenu: (x, y) => {
                const p = mapToItem(panel, x, y)
                rowMenu.show(index, p.x, p.y)
            }
        }
    }

    Parts.QueuePanelDrag {
        id: drag
        objectName: "queuePanelDrag"
        anchors.fill: list
        anchors.rightMargin: Metrics.gap10
        rows: list
        model: queue
        reorderable: queue.key === ""
        onPlayRequested: (row) => queue.play(row)
    }

    QueueDropArea {
        objectName: "queueDropArea"
        anchors.fill: list
        rows: list
        firstMovable: drag.firstMovable
        ordered: queue.key === "" && Player.playing
    }

    Text {
        visible: queue.count === 0
        anchors.centerIn: list
        text: I18n.tr("Nothing queued.", I18n.rev)
        font.pointSize: Type.body
        color: Theme.color.textTertiary
    }

    Parts.QueueFooter {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        onClear: Player.clearQueue()
        sleepLeft: Controls.sleepLeft
        onTimer: sleep.open()
        infinite: Controls.infinite
        onInfiniteToggled: Controls.chooseInfinite(!Controls.infinite)
        onSearched: (text) => queue.key = text
        onSave: AddToPlaylist.saveQueue(I18n.trArgs("Queue · {}", [Qt.locale().toString(new Date(), Locale.ShortFormat)], I18n.rev), 0)
    }

    Timers.SleepTimer { id: sleep; parent: foot; anchors.centerIn: undefined; x: foot.width - width - Metrics.gap6; y: -height - Metrics.gap6 }

    TrackMenu {
        id: rowMenu
        objectName: "queueRowMenu"
        model: queue
    }
}
