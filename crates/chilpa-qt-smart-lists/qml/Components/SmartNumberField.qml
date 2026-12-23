import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Theme/SmartText.js" as SmartText

// One number of a rule, written as its kind is said: a length as 3:30, a
// rate in kHz, a day as 2026-12-31. What is not a number yet has a red edge
// and keeps the value it had.
Row {
    id: number
    // "int", "float", "days", "length", "rate" or "date".
    property string base: "int"
    property var value: 0
    readonly property bool broken: SmartText.read(base, field.text) === null
    signal edited(var value)
    spacing: Metrics.gap6

    function write() { if (!field.editing) field.text = SmartText.written(base, value) }
    onValueChanged: write()
    onBaseChanged: write()
    Component.onCompleted: write()

    TextField {
        id: field
        objectName: "smartNumber"
        width: number.base === "date" ? SmartTheme.dateWide : SmartTheme.numberWide
        height: Metrics.fieldHeightLarge
        placeholder: number.base === "date" ? I18n.tr("YYYY-MM-DD", I18n.rev) : ""
        onTextEdited: { const n = SmartText.read(number.base, text); if (n !== null) number.edited(n) }
        onEditingFinished: Qt.callLater(number.write)
        Rectangle { anchors.fill: parent; visible: number.broken; radius: parent.radius; color: "transparent"; border.width: Metrics.hairline; border.color: Theme.color.statusNegative }
    }
    Text {
        anchors.verticalCenter: parent.verticalCenter
        visible: text !== ""
        text: number.base === "days" ? I18n.tr("days", I18n.rev) : number.base === "rate" ? "kHz" : ""
        font.pointSize: Type.meta
        color: Theme.color.textSecondary
    }
}
