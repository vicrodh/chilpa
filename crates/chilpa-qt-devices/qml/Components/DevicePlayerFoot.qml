import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The foot of the player's view: its pages and, while files are checked
// there, how many, Remove from device and Clear, why a removal was refused,
// and that nothing leaves the player before a review is approved. A narrow
// window keeps it to two lines: the count beside the pages, then the two
// actions; the note goes with Remove, and Changes lists what waits.
Column {
    id: foot
    property var device: ({})
    property bool busy: false
    property bool narrow: false
    // Checks not yet in Changes.
    property real unstaged: 0
    // The status error, shown here only when staging was refused here.
    property var error: null
    property bool stageFailed: false
    signal pageAsked(int page)
    signal stageAsked()
    signal clearAsked()
    readonly property bool checking: unstaged > 0
    readonly property bool paged: (device.pages || 1) > 1
    readonly property string note: I18n.tr("Nothing is deleted yet: removals wait in Changes until you approve them.", I18n.rev)
    spacing: Metrics.gap8

    // The checked bytes count the staged files too; they are said only when every check is still here.
    component CheckedCount: Text {
        // One count on screen at a time: beside the pages on a narrow window, beside the actions otherwise.
        property bool narrowOne: false
        objectName: narrowOne === foot.narrow ? "devicePlayerCheckedCount" : ""
        height: Metrics.pillHeight
        verticalAlignment: Text.AlignVCenter
        // The translator takes a 32-bit whole number; the facade never stages that many.
        text: [I18n.trCount("{} file checked", "{} files checked", Math.min(foot.unstaged, 2147483647), I18n.rev), foot.unstaged === foot.device.checked_count ? foot.device.checked_bytes : ""].filter(Boolean).join(" · ")
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: Type.row
        font.weight: Type.semibold
        color: Theme.color.textPrimary
    }
    Rectangle { visible: foot.narrow && foot.checking; width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
    Item {
        visible: foot.paged || (foot.narrow && foot.checking)
        width: parent.width
        height: Math.max(pager.height, foot.narrow && foot.checking ? Metrics.pillHeight : 0)
        CheckedCount { narrowOne: true; visible: foot.narrow && foot.checking; anchors.verticalCenter: parent.verticalCenter; width: Math.min(implicitWidth, Math.max(0, parent.width - (foot.paged ? pager.width + Metrics.gap12 : 0))) }
        DevicePager { id: pager; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; controlPrefix: "devicePlayer"; page: foot.device.page || 0; pages: foot.device.pages || 1; busy: foot.busy; onPageAsked: page => foot.pageAsked(page) }
    }
    DeviceNotice { objectName: "deviceStageError"; width: parent.width; visible: checks.visible && foot.stageFailed && !!foot.error; error: foot.stageFailed ? foot.error : null; busy: foot.busy }
    Rectangle { visible: checks.visible && !foot.narrow; width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
    Flow {
        id: checks
        objectName: "devicePlayerChecked"
        visible: foot.checking
        width: parent.width
        spacing: Metrics.gap12
        CheckedCount { visible: !foot.narrow; width: Math.min(implicitWidth, checks.width) }
        PillButton {
            id: remove
            objectName: "deviceStageRemovals"
            text: I18n.tr("Remove from device", I18n.rev)
            maximumWidth: checks.width
            enabled: !foot.busy
            Accessible.role: Accessible.Button
            Accessible.name: text
            // On a narrow foot the note is not drawn: the button says it, on hover and with the keyboard.
            Accessible.description: foot.narrow ? foot.note : ""
            Accessible.onPressAction: if (enabled) clicked()
            onClicked: foot.stageAsked()
            function tip(on) { if (on && foot.narrow) TipState.show(foot.note, remove); else TipState.hide(remove) }
            onActiveFocusChanged: tip(activeFocus)
            HoverHandler { enabled: foot.narrow; onHoveredChanged: remove.tip(hovered) }
            Component.onDestruction: TipState.hide(remove)
        }
        PillButton {
            objectName: "deviceClearChecks"
            kind: "ghost"
            text: I18n.tr("Clear", I18n.rev)
            maximumWidth: checks.width
            enabled: !foot.busy
            Accessible.role: Accessible.Button
            Accessible.name: text
            Accessible.onPressAction: if (enabled) clicked()
            onClicked: foot.clearAsked()
        }
    }
    Text { objectName: "devicePlayerRemovalNote"; visible: checks.visible && !foot.narrow; width: parent.width; wrapMode: Text.WordWrap; text: foot.note; textFormat: Text.PlainText; font.pointSize: Type.small; color: Theme.color.textSecondary }
}
