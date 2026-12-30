import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// What a finished sync leaves to say: how much it copied, the files it went on
// without and why, and what to do next with the player.
Column {
    id: end
    property var ending: ({})
    property var skipped: []
    property int skippedCount: 0
    spacing: Metrics.gap8

    Text { objectName: "deviceEndingCopied"; width: parent.width; visible: text !== ""; elide: Text.ElideRight; text: end.ending?.copied || ""; textFormat: Text.PlainText; font.pointSize: Type.row; color: Theme.color.textPrimary }
    Text { objectName: "deviceEndingSkipped"; width: parent.width; visible: text !== ""; wrapMode: Text.WordWrap; text: end.ending?.skipped || ""; textFormat: Text.PlainText; font.pointSize: Type.row; font.weight: Type.semibold; color: Theme.color.statusNegative }
    ListView {
        id: files
        objectName: "deviceEndingFiles"
        visible: count > 0
        width: parent.width
        height: Math.min(contentHeight, DeviceLayout.stackedLineHeight * 3) // derived: three files, then it scrolls
        clip: true
        model: end.skipped
        reuseItems: true
        boundsBehavior: Flickable.StopAtBounds
        delegate: Column {
            id: file
            required property var modelData
            width: ListView.view.width
            bottomPadding: Metrics.gap8
            Accessible.role: Accessible.ListItem
            Accessible.name: [title.text, why.text].join(", ")
            Text { id: title; width: parent.width; elide: Text.ElideMiddle; text: file.modelData.title || file.modelData.path || ""; textFormat: Text.PlainText; font.pointSize: Type.row; color: Theme.color.textPrimary }
            Text { id: why; width: parent.width; wrapMode: Text.WordWrap; text: file.modelData.reason || ""; textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textSecondary }
        }
    }
    Text { objectName: "deviceEndingMore"; width: parent.width; visible: end.skipped.length > 0 && end.skippedCount > end.skipped.length; text: I18n.trCount("and {} more file", "and {} more files", Math.max(0, end.skippedCount - end.skipped.length), I18n.rev); textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textSecondary }
    Text { objectName: "deviceEndingNext"; width: parent.width; visible: text !== ""; wrapMode: Text.WordWrap; text: end.ending?.next || ""; textFormat: Text.PlainText; font.pointSize: Type.row; color: Theme.color.textPrimary }
}
