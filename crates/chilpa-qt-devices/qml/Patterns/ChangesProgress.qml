import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// A sync while it runs and after it: the transfer with its count and file;
// the last sync with its summary, what it left out, the next step and Eject; how far a cancelled one got; an interrupted
// one with its notice, its details open, and Recover. A cancelled or failed
// review gives back the removals chosen in Device. The changes stay listed
// under a running or finished sync. The head scrolls when the window is short,
// so the list keeps a usable height and Cancel is always in view.
Item {
    id: progress
    property var backend: null
    property var document: ({})
    property var status: ({})
    property var device: ({})
    property var rows: []
    property int page: 0
    property bool busy: false
    property bool narrow: false
    signal deviceAsked()
    readonly property string phase: status.phase || ""
    readonly property bool finished: phase === "done" || phase === "ejecting"
    readonly property bool stopped: phase === "error" || phase === "cancelled"
    readonly property bool recovery: status.error?.recovery === true
    readonly property int staged: Math.max(0, Math.floor(Number(device.staged_count) || 0))
    readonly property bool counted: (status.total || 0) > 0
    readonly property real fraction: Math.min(1, Math.max(0, Number(status.progress) || 0))
    // Header, two rows and the pager: the list never gets less than this while the head can scroll.
    readonly property real listFloor: DeviceLayout.tableHeader + Metrics.hairline + DeviceLayout.stackedLineHeight * 2 + DeviceLayout.lineHeight // derived: header, two stacked rows and the pager line

    Flickable {
        id: top
        objectName: "deviceProgressHead"
        width: parent.width
        height: Math.min(head.implicitHeight, Math.max(0, progress.height - foot.height - (progress.stopped ? 0 : progress.listFloor) - Metrics.gap24)) // derived: the gaps over and under the list
        contentWidth: width
        contentHeight: head.implicitHeight
        clip: true
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
        Column {
            id: head
            width: Math.min(top.width, Metrics.articleWidth)
            spacing: Metrics.gap12
            Row {
                width: parent.width
                spacing: Metrics.gap10
                Icon { id: alert; visible: progress.phase === "error"; anchors.verticalCenter: parent.verticalCenter; glyph: Icons.alertTriangle; size: Metrics.iconMd; color: Theme.color.statusNegative }
                Text { objectName: "deviceProgressTitle"; width: parent.width - (alert.visible ? alert.width + parent.spacing : 0); elide: Text.ElideRight; text: progress.status.label || ""; textFormat: Text.PlainText; font.pointSize: Type.section; font.weight: Type.heading; font.letterSpacing: Type.sectionTracking; color: Theme.color.textPrimary }
            }
            DeviceNotice { objectName: "deviceProgressNotice"; width: parent.width; visible: !!progress.status.error; error: progress.status.error || null; busy: progress.busy; openDetails: true; onReleaseAsked: progress.backend.releasePlayer() }
            Text { objectName: "deviceProgressSummary"; width: parent.width; visible: progress.finished && text !== ""; wrapMode: Text.WordWrap; text: progress.status.summary || ""; textFormat: Text.PlainText; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
            Text { objectName: "deviceProgressCovers"; width: parent.width; visible: progress.finished && (progress.status.covers || 0) > 0; wrapMode: Text.WordWrap; text: I18n.trCount("{} album got its cover on the player.", "{} albums got their cover on the player.", Math.max(0, progress.status.covers || 0), I18n.rev); textFormat: Text.PlainText; font.pointSize: Type.row; color: Theme.color.textPrimary }
            SyncEnding { objectName: "deviceProgressEnding"; width: parent.width; visible: progress.finished; ending: progress.status.ending || ({}); skipped: progress.status.skipped || []; skippedCount: progress.status.skipped_count || 0 }
            Rectangle {
                objectName: "deviceProgressBar"
                readonly property real fill: width * progress.fraction
                visible: progress.counted && !progress.finished
                width: parent.width
                height: Metrics.progressHover
                radius: height / 2 // derived: rounded ends
                color: Theme.color.strokeHairline
                clip: true
                Accessible.role: Accessible.ProgressBar
                Accessible.name: progress.status.progress_text || progress.status.label || ""
                Rectangle { width: parent.fill; height: parent.height; radius: parent.radius; color: progress.stopped ? Theme.color.textSecondary : Theme.color.accent }
            }
            Text { objectName: "deviceProgressText"; width: parent.width; visible: progress.counted && !progress.finished; elide: Text.ElideRight; text: progress.status.progress_text || ""; textFormat: Text.PlainText; font.pointSize: Type.row; color: Theme.color.textSecondary }
            Text { objectName: "deviceProgressCurrent"; width: parent.width; visible: text !== "" && !progress.finished; elide: Text.ElideMiddle; text: progress.status.current || ""; textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textSecondary }
        }
    }
    DeviceChanges {
        y: top.height + Metrics.gap16
        width: parent.width
        height: Math.max(0, foot.y - y - Metrics.gap12)
        visible: !progress.stopped
        rows: progress.rows
        page: progress.page
        pages: progress.document.page_count || 1
        busy: progress.busy
        narrow: progress.narrow
        onPageAsked: at => progress.backend.changePage(at)
    }
    Column {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        spacing: Metrics.gap8
        Rectangle { width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
        Flow {
            width: parent.width
            spacing: Metrics.gap16
            Text { objectName: "deviceProgressLeave"; visible: progress.busy && progress.phase === "transferring"; width: Math.min(implicitWidth, parent.width); wrapMode: Text.WordWrap; text: I18n.tr("You can leave this screen: the transfer finishes on its own. Cancelling keeps what is already copied and can be recovered.", I18n.rev); textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textSecondary }
            PillButton { objectName: "deviceCancel"; visible: progress.busy && progress.phase !== "ejecting"; text: I18n.tr("Cancel", I18n.rev); enabled: progress.phase !== "cancelling"; Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: progress.backend.cancel() }
            PillButton { objectName: "deviceRecover"; visible: !progress.busy && progress.recovery; kind: "primary"; text: I18n.tr("Recover interrupted sync", I18n.rev); Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: progress.backend.preview(true) }
            PillButton { objectName: "deviceEject"; visible: progress.status.ending?.can_eject === true; kind: "primary"; text: I18n.tr("Eject", I18n.rev); enabled: !progress.busy; Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: progress.backend.eject() }
            PillButton { objectName: "deviceSeePlayer"; visible: !progress.busy && progress.phase === "done" && progress.status.ejected !== true; text: I18n.tr("See what is on the player", I18n.rev); Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: progress.deviceAsked() }
            PillButton { objectName: "deviceChangeRemovals"; visible: !progress.busy && progress.stopped && !progress.recovery && progress.staged > 0; kind: "ghost"; text: I18n.tr("Change removals", I18n.rev); Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: progress.backend.discardReview() }
            PillButton { objectName: "deviceReviewAgain"; visible: !progress.busy && !progress.recovery; text: I18n.tr("Review again", I18n.rev); enabled: progress.document.can_review === true; Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: progress.backend.preview(false) }
        }
    }
}
