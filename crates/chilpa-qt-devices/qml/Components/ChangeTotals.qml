import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// How many files a review copies, updates and removes, in three large numbers
// that filter the list under them. A press shows that kind alone; the same
// press again shows them all. A kind with none is dimmed and takes no press.
Flow {
    id: totals
    property int copies: 0
    property int updates: 0
    property int removals: 0
    property string shown: ""
    signal activated(string kind)
    spacing: Metrics.gap24

    Repeater {
        model: [
            { kind: "copy", count: Math.max(0, totals.copies), text: I18n.tr("Copy", I18n.rev) },
            { kind: "update", count: Math.max(0, totals.updates), text: I18n.tr("Update", I18n.rev) },
            { kind: "remove", count: Math.max(0, totals.removals), text: I18n.tr("Remove", I18n.rev) }
        ]
        Item {
            id: total
            required property var modelData
            readonly property bool chosen: modelData.kind === totals.shown
            readonly property color ink: modelData.kind === "remove" && modelData.count > 0 ? Theme.color.statusNegative : Theme.color.textPrimary
            function press() { if (enabled) totals.activated(modelData.kind) }
            objectName: "deviceTotal_" + modelData.kind
            implicitWidth: Math.max(number.implicitWidth, word.implicitWidth)
            implicitHeight: words.height + Metrics.gap4 + mark.height
            enabled: modelData.count > 0
            opacity: enabled ? 1 : Metrics.disabledOpacity
            activeFocusOnTab: enabled
            Accessible.role: Accessible.Button
            Accessible.name: modelData.text + ", " + modelData.count
            Accessible.checkable: true
            Accessible.checked: chosen
            Accessible.onPressAction: press()
            Keys.onSpacePressed: press()
            Keys.onReturnPressed: press()
            Column {
                id: words
                Text { id: number; objectName: "deviceTotalCount"; text: Number(total.modelData.count).toLocaleString(Qt.locale(), "f", 0); textFormat: Text.PlainText; font.pointSize: Type.title; font.weight: Type.heading; font.letterSpacing: Type.titleTracking; color: total.ink }
                Text { id: word; text: total.modelData.text; textFormat: Text.PlainText; font.capitalization: Font.AllUppercase; font.pointSize: Type.label; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: total.chosen || hover.hovered ? Theme.color.textPrimary : Theme.color.textSecondary }
            }
            Rectangle { id: mark; objectName: "deviceTotalMark"; y: words.height + Metrics.gap4; width: parent.width; height: Metrics.gap2; color: total.chosen ? Theme.color.accent : "transparent" }
            HoverHandler { id: hover; enabled: total.enabled; cursorShape: Qt.PointingHandCursor }
            TapHandler { enabled: total.enabled; onTapped: total.press() }
            FocusRing { control: total }
        }
    }
}
