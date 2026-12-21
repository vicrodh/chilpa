import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A settings row's select. The output device's has the button that lists
// the outputs again beside it, for a device plugged in where nothing watches.
Row {
    id: field
    required property var setting
    // How wide the row lets the control be.
    property real room: 0
    property string value: setting.value
    property string refreshTip
    signal picked(string value)
    signal refresh()
    spacing: Metrics.gap8
    SelectField {
        objectName: "settingSelect." + field.setting.key
        // Its options whole, in the field and in the list, as far as the row goes.
        width: Math.min(wholeWidth, field.room - (refresh.visible ? refresh.width + field.spacing : 0))
        menuWidthLimit: Math.max(Metrics.menuMaxWidth, field.room)
        enabled: field.setting.control !== "fixed"
        options: field.setting.options
        values: field.setting.optionValues
        marks: field.setting.marks
        value: field.value
        onPicked: (value) => field.picked(value)
    }
    IconButton {
        id: refresh
        objectName: "outputsRefresh"
        visible: field.setting.control === "device"
        anchors.verticalCenter: parent.verticalCenter
        tip: field.refreshTip
        glyph: Icons.refresh
        onClicked: field.refresh()
    }
}
