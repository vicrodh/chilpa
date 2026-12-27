import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A pill that is read by what it says and what it says it of: several on the
// page say the same.
PillButton {
    id: pill
    property string subject
    Accessible.role: Accessible.Button
    Accessible.name: subject === "" ? text : text + ", " + subject
    Accessible.focusable: true
    Accessible.onPressAction: if (enabled) clicked()
}
