import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A review while it runs, always open: its stage in large, the bar and the
// count, the bytes chosen, the file it reads, and each stage it passed, named,
// with the last count it showed. Stages do not come in a fixed order, so the
// list is what this review has seen, not what is still to come.
Item {
    id: review
    property var backend: null
    property var status: ({})
    // The stages seen in this review, in order; at most 16 are kept.
    property var steps: []
    readonly property string stageText: status.phase === "cancelling" || !status.review_stage_label ? status.label || "" : status.review_stage_label
    // The share of the work done, clamped so odd counts never leave the bar.
    readonly property real fraction: (status.total || 0) > 0 ? Math.max(0, Math.min(1, (status.completed || 0) / status.total)) : 0
    property bool wasRunning: false
    function note() {
        // A review that starts after one that ended begins with no stages.
        const running = status.phase === "preparing" || status.phase === "cancelling"
        if (running && !wasRunning) steps = []
        wasRunning = running
        const key = status.review_stage || ""
        if (key === "") return
        const seen = { key: key, label: status.review_stage_label || status.label || "", count: status.review_progress_text || "" }
        const kept = steps.filter(step => step.key !== key)
        steps = kept.slice(Math.max(0, kept.length - 15)).concat([seen]) // derived: room for the one added, 16 in all
    }
    onStatusChanged: note()
    Component.onCompleted: note()

    Flickable {
        id: body
        objectName: "deviceReviewBody"
        width: parent.width
        // Above the footer: what the head and the stages need, or what the footer leaves.
        height: Math.min(contentHeight, Math.max(0, parent.height - footer.height - Metrics.gap16))
        contentWidth: width
        contentHeight: column.height
        clip: true
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
    Column {
        id: column
        width: Math.min(body.width, Metrics.articleWidth)
        spacing: Metrics.gap24
    Column {
        id: progress
        objectName: "deviceReviewProgress"
        width: parent.width
        spacing: Metrics.gap14
        Accessible.role: Accessible.ProgressBar
        Accessible.name: review.stageText
        Accessible.description: review.status.review_progress_text || ""
        Text {
            objectName: "deviceReviewStage"
            width: parent.width
            text: review.stageText
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            maximumLineCount: 3 // derived: a long stage name stays three lines
            elide: Text.ElideRight
            font.pointSize: Type.section
            font.weight: Type.heading
            font.letterSpacing: Type.sectionTracking
            color: Theme.color.textPrimary
        }
        Rectangle {
            id: bar
            objectName: "deviceReviewBar"
            readonly property alias fill: fillBar
            width: parent.width
            height: Metrics.progressHover
            radius: height / 2 // derived: rounded ends
            color: Theme.color.strokeHairline
            clip: true
            Rectangle { id: fillBar; width: bar.width * review.fraction; height: parent.height; radius: parent.radius; color: Theme.color.accent }
        }
        Flow {
            width: parent.width
            spacing: Metrics.gap16
            Text { visible: text !== ""; width: Math.min(implicitWidth, parent.width); elide: Text.ElideRight; text: review.status.review_progress_text || ""; textFormat: Text.PlainText; font.pointSize: Type.row; color: Theme.color.textPrimary }
            Text { visible: !!review.status.selected_bytes; width: Math.min(implicitWidth, parent.width); elide: Text.ElideRight; text: I18n.trArgs("{} selected", [review.status.selected_bytes || ""], I18n.rev); textFormat: Text.PlainText; font.pointSize: Type.row; color: Theme.color.textSecondary }
        }
        Text { width: parent.width; visible: text !== ""; text: review.status.current || ""; textFormat: Text.PlainText; elide: Text.ElideMiddle; font.pointSize: Type.meta; color: Theme.color.textSecondary }
    }
    Column {
        width: parent.width
        spacing: Metrics.gap2
        Repeater {
            model: review.steps
            Item {
                id: step
                required property var modelData
                required property int index
                readonly property bool done: index < review.steps.length - 1
                objectName: "deviceReviewStep_" + index
                width: parent.width
                height: Metrics.button32
                clip: true
                Accessible.role: Accessible.ListItem
                Accessible.name: step.modelData.label
                Accessible.description: (step.done ? I18n.tr("Done", I18n.rev) : I18n.tr("Now", I18n.rev)) + (step.modelData.count ? " · " + step.modelData.count : "")
                Icon { visible: step.done; x: (DeviceLayout.stepMark - width) / 2; anchors.verticalCenter: parent.verticalCenter; glyph: Icons.check; size: Metrics.iconSm; color: Theme.color.statusPositive }
                Rectangle {
                    visible: !step.done
                    x: (DeviceLayout.stepMark - width) / 2
                    anchors.verticalCenter: parent.verticalCenter
                    width: Metrics.gap10
                    height: Metrics.gap10
                    radius: width / 2 // derived: the stage now is a dot
                    color: Theme.color.accent
                }
                Text { x: DeviceLayout.stepMark + Metrics.gap12; width: Math.max(0, parent.width - x - count.width - Metrics.gap8); anchors.verticalCenter: parent.verticalCenter; text: step.modelData.label; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: step.done ? Type.regular : Type.semibold; color: Theme.color.textPrimary }
                Text { id: count; objectName: "deviceReviewStepCount"; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; width: Math.min(implicitWidth, parent.width / 2); elide: Text.ElideRight; text: step.modelData.count; textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textSecondary } // derived: a count takes its measured width, at most half the line
            }
        }
    }
    }
    }
    Column {
        id: footer
        anchors.bottom: parent.bottom
        width: parent.width
        spacing: Metrics.gap8
        Rectangle { width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
        Flow {
            width: parent.width
            spacing: Metrics.gap16
            Text { objectName: "deviceReviewNote"; width: Math.min(implicitWidth, parent.width); height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight; text: I18n.tr("Your music on the player stays as it is while Chilpa reviews.", I18n.rev); font.pointSize: Type.meta; color: Theme.color.textSecondary }
            PillButton {
                objectName: "deviceCancel"
                text: I18n.tr("Cancel", I18n.rev)
                enabled: review.status.phase !== "cancelling"
                Accessible.role: Accessible.Button
                Accessible.name: text
                Accessible.onPressAction: if (enabled) clicked()
                onClicked: review.backend.cancel()
            }
        }
    }
}
