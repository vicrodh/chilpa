import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// A review ready to sync: what it copies, updates and removes in three numbers
// that filter the list, what it warns about, the covers it
// adds or leaves as they are on the player, the duplicates it clears, the
// space it leaves, every change with its origin, one approval for each origin
// it removes from, verification and Sync now. Sync now waits for every
// approval the review asks; a new review clears the approvals and the
// verification. Change removals drops the review and lists the removals chosen
// in Device again. The head scrolls when the window is short, so the changes
// keep a usable list and the footer never covers it.
Item {
    id: ready
    property var backend: null
    property var document: ({})
    property var status: ({})
    property var device: ({})
    property var rows: []
    property int page: 0
    property bool busy: false
    property bool narrow: false
    readonly property string token: status.plan || ""
    readonly property var labels: status.approval_labels || ({})
    // The removals chosen in Device, as a whole number whatever the facade sends.
    readonly property int staged: Math.max(0, Math.floor(Number(device.staged_count) || 0))
    readonly property bool approved: ((status.removals_managed || 0) === 0 || managed.checked)
        && ((status.removals_other || 0) === 0 || other.checked) && ((status.removals_foreign || 0) === 0 || foreign.checked)
    // Header, two rows and the pager: the list never gets less than this while the head can scroll.
    readonly property real listFloor: DeviceLayout.tableHeader + Metrics.hairline + DeviceLayout.stackedLineHeight * 2 + DeviceLayout.lineHeight // derived: header, two stacked rows and the pager line
    onTokenChanged: { managed.checked = false; other.checked = false; foreign.checked = false; verification.checked = false }

    Flickable {
        id: top
        objectName: "deviceReadyHead"
        width: parent.width
        height: Math.min(head.implicitHeight, Math.max(0, ready.height - foot.height - ready.listFloor - Metrics.gap24)) // derived: the gaps over and under the list
        contentWidth: width
        contentHeight: head.implicitHeight
        clip: true
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
        Column {
            id: head
            width: top.width
            spacing: Metrics.gap6
            Text { objectName: "deviceReadyTitle"; width: parent.width; elide: Text.ElideRight; text: ready.status.label || ""; textFormat: Text.PlainText; font.pointSize: Type.section; font.weight: Type.heading; font.letterSpacing: Type.sectionTracking; color: Theme.color.textPrimary }
            Text { objectName: "deviceReadySummary"; width: parent.width; wrapMode: Text.WordWrap; text: [ready.status.summary, ready.status.required ? I18n.trArgs("{} required", [ready.status.required], I18n.rev) : ""].filter(Boolean).join(" · "); textFormat: Text.PlainText; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
            ChangeTotals {
                objectName: "deviceReadyTotals"
                width: parent.width
                visible: ready.token !== ""
                copies: ready.status.copies || 0
                updates: ready.status.updates || 0
                removals: ready.status.removals || 0
                shown: ready.document.change_shown || ""
                onActivated: kind => ready.backend.showChanges(kind)
            }
            Repeater {
                model: [
                    // What may be a mistake comes first, in the negative color.
                    { name: "deviceReadyLeaving", warns: true, shown: !!ready.status.leaving_warning, text: ready.status.leaving_warning || "" },
                    { name: "deviceReadyTooLarge", warns: true, shown: (ready.status.too_large_count || 0) > 0, text: I18n.trCount("{} track is over 4 GB, more than this storage's FAT32 format holds in one file, and is not copied:", "{} tracks are over 4 GB, more than this storage's FAT32 format holds in one file, and are not copied:", ready.status.too_large_count || 0, I18n.rev) + " " + (ready.status.too_large || []).join(", ") + ((ready.status.too_large_count || 0) > (ready.status.too_large || []).length ? ", …" : "") },
                    { name: "deviceReadyCovers", shown: (ready.status.covers || 0) > 0, text: I18n.trCount("{} album gets a cover.jpg: its cover is not inside the files.", "{} albums get a cover.jpg: their cover is not inside the files.", ready.status.covers || 0, I18n.rev) },
                    { name: "deviceReadyCoversMissing", shown: (ready.status.covers_missing || []).length > 0, text: I18n.trArgs("No cover to copy for: {}", [(ready.status.covers_missing || []).join(", ")], I18n.rev) },
                    // Selected music with no file at hand stays off the player this time; the rest goes on.
                    { name: "deviceReadyLeftOut", shown: (ready.status.left_out_count || 0) > 0, text: I18n.trCount("{} track is not copied this time, its file is not at hand:", "{} tracks are not copied this time, their files are not at hand:", ready.status.left_out_count || 0, I18n.rev) + " " + (ready.status.left_out || []).join(", ") + ((ready.status.left_out_count || 0) > (ready.status.left_out || []).length ? ", …" : "") },
                    { name: "deviceReadyDuplicates", shown: (ready.status.duplicates || 0) > 0, text: I18n.trCount("{} file is a duplicate with the same content. One of each stays.", "{} files are duplicates with the same content. One of each stays.", ready.status.duplicates || 0, I18n.rev) },
                    { name: "deviceReadyAdopted", shown: !!ready.status.adopted_text, text: ready.status.adopted_text || "" },
                    { name: "deviceReadyKept", shown: (ready.status.kept_staged || 0) > 0, text: I18n.trCount("{} file chosen in Device stays: this computer still syncs it.", "{} files chosen in Device stay: this computer still syncs them.", ready.status.kept_staged || 0, I18n.rev) },
                    // Albums whose folder already holds a picture Chilpa did not place: it stays and nothing is copied.
                    { name: "deviceReadyKeptCovers", shown: (ready.status.kept_covers || 0) > 0, text: I18n.trCount("{} album keeps the picture already on the player", "{} albums keep the picture already on the player", ready.status.kept_covers || 0, I18n.rev) }
                ]
                Text { required property var modelData; objectName: modelData.name; visible: modelData.shown; width: head.width; wrapMode: Text.WordWrap; text: modelData.text; textFormat: Text.PlainText; font.pointSize: Type.row; color: modelData.warns === true ? Theme.color.statusNegative : Theme.color.textPrimary }
            }
            CapacityBar {
                objectName: "deviceReadyCapacity"
                visible: ready.device.loaded === true
                width: Math.min(parent.width, DeviceLayout.capacityWidth)
                space: ready.device.space || ({})
                adding: Math.max(0, (ready.status.copy_bytes || 0) - (ready.status.removal_bytes || 0))
                addingText: "+ " + (ready.status.copy_bytes_text || "")
                freeText: ready.status.available_after_text || ""
                low: (ready.status.available_after || 0) === 0 && (ready.status.copy_bytes || 0) > 0
            }
        }
    }
    DeviceChanges {
        y: top.height + Metrics.gap16
        width: parent.width
        height: Math.max(0, foot.y - y - Metrics.gap12)
        rows: ready.rows
        page: ready.page
        pages: ready.document.page_count || 1
        busy: ready.busy
        narrow: ready.narrow
        onPageAsked: at => ready.backend.changePage(at)
    }
    Column {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        spacing: Metrics.gap8
        Rectangle { width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
        Flow {
            width: parent.width
            spacing: Metrics.gap24
            Column {
                objectName: "deviceApprovals"
                visible: (ready.status.removals || 0) > 0
                spacing: Metrics.gap4
                Text { width: Math.min(implicitWidth, foot.width); elide: Text.ElideRight; text: I18n.tr("Removals need your approval", I18n.rev); textFormat: Text.PlainText; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
                CircleCheck { id: managed; objectName: "deviceApproveRemovals"; visible: (ready.status.removals_managed || 0) > 0; width: Math.min(implicitWidth, foot.width); text: ready.labels.managed || ""; enabled: !ready.busy; Accessible.name: text }
                CircleCheck { id: other; objectName: "deviceApproveOther"; visible: (ready.status.removals_other || 0) > 0; width: Math.min(implicitWidth, foot.width); text: ready.labels.other || ""; enabled: !ready.busy; Accessible.name: text }
                CircleCheck { id: foreign; objectName: "deviceApproveForeign"; visible: (ready.status.removals_foreign || 0) > 0; width: Math.min(implicitWidth, foot.width); text: ready.labels.foreign || ""; enabled: !ready.busy; Accessible.name: text }
            }
            Column {
                spacing: Metrics.gap4
                CircleCheck { id: verification; objectName: "deviceVerifyCopies"; width: Math.min(implicitWidth, foot.width); text: I18n.tr("Verify files after transfer", I18n.rev); enabled: !ready.busy && ((ready.status.copies || 0) + (ready.status.updates || 0)) > 0; Accessible.name: text }
                Text { objectName: "deviceReadyNote"; width: Math.min(implicitWidth, foot.width); wrapMode: Text.WordWrap; text: ready.status.review_note || I18n.tr("Original music files", I18n.rev); textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textSecondary }
            }
            PillButton {
                objectName: "deviceSyncNow"
                kind: "primary"
                text: I18n.tr("Sync now", I18n.rev)
                enabled: !ready.busy && ready.status.can_sync === true && ready.approved
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: ready.backend.apply(ready.token, managed.checked, other.checked, foreign.checked, verification.checked)
            }
            PillButton {
                objectName: "deviceChangeRemovals"
                visible: ready.staged > 0
                kind: "ghost"
                text: I18n.tr("Change removals", I18n.rev)
                enabled: !ready.busy
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: ready.backend.discardReview()
            }
        }
    }
}
