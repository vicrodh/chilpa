import QtQuick
import QtQuick.Controls.Basic as Controls
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// Changes before a review: what reviewing does, and the files chosen in
// Device that wait to be removed, each of which can stay after all. Nothing
// leaves the player before a review lists it and its removal is approved.
// The list is one tab stop: arrows move, Enter and Space keep the file on the
// player.
Item {
    id: before
    property var backend: null
    property var document: ({})
    property var device: ({})
    property bool busy: false
    property bool narrow: false
    readonly property var staged: device.staged || []
    readonly property int stagedCount: Math.max(0, Number(device.staged_count) || 0)
    // The facade lists a bounded part of what is staged; the rest is said, not drawn.
    readonly property int unlisted: Math.max(0, stagedCount - staged.length)
    // A narrow window, or a pane as narrow as one, folds the origin into the file's line.
    readonly property real originWidth: narrow || width < DeviceLayout.narrowWidth ? 0 : DeviceLayout.originColumn
    readonly property real tail: DeviceLayout.sizeWidth + Metrics.button32
    function keep(index) {
        const entry = staged[index]
        if (busy || !entry || !backend) return
        backend.unstageDeviceRemoval(entry.path, entry.storage === true)
    }

    Column {
        id: head
        width: parent.width
        spacing: Metrics.gap12
        Text { objectName: "deviceBeforeReview"; width: parent.width; text: I18n.tr("Review changes to check what this storage needs.", I18n.rev); textFormat: Text.PlainText; wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textSecondary }
        Flow {
            visible: before.staged.length > 0
            width: parent.width
            spacing: Metrics.gap12
            Text { objectName: "deviceStagedCount"; width: Math.min(implicitWidth, parent.width); height: Metrics.button28; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight; text: [I18n.trCount("{} file waits to be removed", "{} files wait to be removed", before.stagedCount, I18n.rev), before.device.staged_bytes].filter(Boolean).join(" · "); textFormat: Text.PlainText; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
            PillButton { objectName: "deviceClearStaged"; kind: "ghost"; text: I18n.tr("Keep all on the player", I18n.rev); enabled: !before.busy; Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: before.backend.clearStagedRemovals() }
        }
    }
    ListView {
        id: list
        objectName: "deviceStagedList"
        y: head.height + Metrics.gap12
        width: parent.width
        height: Math.max(0, foot.y - y - Metrics.gap12 - (more.visible ? more.height + Metrics.gap4 : 0))
        visible: before.staged.length > 0
        clip: true
        model: before.staged
        reuseItems: true
        activeFocusOnTab: visible && !before.busy
        keyNavigationEnabled: true
        boundsBehavior: Flickable.StopAtBounds
        Controls.ScrollBar.vertical: ViewportScrollBar { gutter: Metrics.gap4 }
        Accessible.role: Accessible.List
        Accessible.name: I18n.tr("Files waiting to be removed", I18n.rev)
        Keys.onPressed: (event) => {
            // Delete would read as removing the file, the opposite of what the key does here.
            const keys = [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space]
            if (event.isAutoRepeat || !keys.includes(event.key)) return
            before.keep(list.currentIndex)
            event.accepted = true
        }
        delegate: Item {
            id: row
            required property var modelData
            required property int index
            readonly property string origin: modelData.origin_label || ""
            width: ListView.view.width - Metrics.gap16
            height: DeviceLayout.lineHeight
            Accessible.role: Accessible.ListItem
            Accessible.name: [modelData.title || modelData.path, origin, modelData.size, I18n.tr("waits to be removed", I18n.rev)].filter(Boolean).join(", ")
            Accessible.onPressAction: before.keep(row.index)
            ListRowSurface { anchors.fill: parent; rowIndex: row.index; selected: list.activeFocus && ListView.isCurrentItem }
            Text { x: Metrics.gap8; width: Math.max(0, row.width - x - before.originWidth - before.tail); anchors.verticalCenter: parent.verticalCenter; text: row.modelData.title || row.modelData.path || ""; textFormat: Text.PlainText; elide: Text.ElideMiddle; font.pointSize: Type.row; font.weight: Type.medium; color: Theme.color.textPrimary }
            Text { objectName: "deviceStagedOrigin"; x: row.width - before.originWidth - before.tail; width: before.originWidth; visible: width > 0; anchors.verticalCenter: parent.verticalCenter; text: row.origin; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.row; color: Theme.color.textSecondary }
            Text { x: row.width - before.tail; width: Math.max(0, DeviceLayout.sizeWidth - Metrics.gap8); horizontalAlignment: Text.AlignRight; anchors.verticalCenter: parent.verticalCenter; elide: Text.ElideRight; text: row.modelData.size || ""; textFormat: Text.PlainText; font.pointSize: Type.row; font.features: { "tnum": 1 }; color: Theme.color.textSecondary }
            BarIconButton {
                objectName: "deviceUnstage"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                activeFocusOnTab: false
                glyph: Icons.x
                tip: I18n.tr("Keep this file on the player", I18n.rev)
                enabled: !before.busy
                onClicked: { list.currentIndex = row.index; before.keep(row.index) }
            }
        }
        FocusRing { control: list; visible: list.activeFocus }
    }
    Text {
        id: more
        objectName: "deviceStagedMore"
        anchors.top: list.bottom
        anchors.topMargin: Metrics.gap4
        width: parent.width
        visible: before.unlisted > 0 && before.staged.length > 0
        elide: Text.ElideRight
        text: I18n.trCount("and {} more file", "and {} more files", before.unlisted, I18n.rev)
        textFormat: Text.PlainText
        font.pointSize: Type.meta
        color: Theme.color.textSecondary
    }
    Column {
        id: foot
        anchors.bottom: parent.bottom
        width: parent.width
        spacing: Metrics.gap8
        Rectangle { width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline }
        PillButton { objectName: "devicePreview"; kind: "primary"; text: I18n.tr("Review changes", I18n.rev); enabled: before.document.can_review === true && !before.busy; Accessible.role: Accessible.Button; Accessible.name: text; Accessible.onPressAction: if (enabled) clicked(); onClicked: before.backend.preview(false) }
    }
}
