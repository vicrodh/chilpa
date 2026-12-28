import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// An icon button the keyboard reaches: Tab stops on it, Space and Enter press
// it, and it is read by what it does and what it does it to.
IconButton {
    id: tool
    // What it acts on, for who cannot see what it is beside.
    property string subject

    activeFocusOnTab: enabled && visible
    Accessible.role: Accessible.Button
    Accessible.name: subject === "" ? tip : tip + ", " + subject
    Accessible.focusable: true
    Accessible.onPressAction: tool.clicked()
    Keys.onPressed: event => {
        if (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter) return
        event.accepted = true
        // Held, it presses once.
        if (!event.isAutoRepeat && !tool.busy) tool.clicked()
    }
    onActiveFocusChanged: activeFocus && tip !== "" ? TipState.show(tip, tool) : TipState.hide(tool)
    FocusRing {}
}
