import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The foot of the player's view: its pages and, while files are checked
// there, how many, Remove from device and Clear, why a removal was refused,
// and that nothing leaves the player before a review is approved.
Column {
    id: foot
    property var device: ({})
    property bool busy: false
    // Checks not yet in Changes.
    property int unstaged: 0
    // The status error, shown here only when staging was refused here.
    property var error: null
    property bool stageFailed: false
    signal pageAsked(int page)
    signal stageAsked()
    signal clearAsked()
    spacing: Metrics.gap8

    Item {
        visible: pager.visible
        width: parent.width
        height: pager.height
        DevicePager { id: pager; anchors.right: parent.right; controlPrefix: "devicePlayer"; page: foot.device.page || 0; pages: foot.device.pages || 1; busy: foot.busy; onPageAsked: page => foot.pageAsked(page) }
    }
    DeviceNotice { objectName: "deviceStageError"; width: parent.width; visible: checks.visible && foot.stageFailed && !!foot.error; error: foot.stageFailed ? foot.error : null; busy: foot.busy }
    Rectangle { visible: checks.visible; width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
    Flow {
        id: checks
        objectName: "devicePlayerChecked"
        visible: foot.unstaged > 0
        width: parent.width
        spacing: Metrics.gap12
        Text {
            objectName: "devicePlayerCheckedCount"
            width: Math.min(implicitWidth, checks.width)
            height: Metrics.pillHeight
            verticalAlignment: Text.AlignVCenter
            // The checked bytes count the staged files too; they are said only when every check is still here.
            text: [I18n.trCount("{} file checked", "{} files checked", foot.unstaged, I18n.rev), foot.unstaged === foot.device.checked_count ? foot.device.checked_bytes : ""].filter(Boolean).join(" · ")
            textFormat: Text.PlainText
            elide: Text.ElideRight
            font.pointSize: Type.row
            font.weight: Type.semibold
            color: Theme.color.textPrimary
        }
        PillButton {
            objectName: "deviceStageRemovals"
            text: I18n.tr("Remove from device", I18n.rev)
            maximumWidth: checks.width
            enabled: !foot.busy
            Accessible.role: Accessible.Button
            Accessible.name: text
            Accessible.onPressAction: if (enabled) clicked()
            onClicked: foot.stageAsked()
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
    Text { visible: checks.visible; width: parent.width; wrapMode: Text.WordWrap; text: I18n.tr("Nothing is deleted yet: removals wait in Changes until you approve them.", I18n.rev); textFormat: Text.PlainText; font.pointSize: Type.small; color: Theme.color.textSecondary }
}
