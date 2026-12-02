import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// An icon button the keyboard can reach: it takes Tab, shows the focus ring,
// answers Enter and Space, and tells assistive tech its name, its role and, as
// a choice of the layout, whether it is the one in use. The kit's IconButton
// draws it and takes the mouse.
Item {
    id: root
    required property string tip
    property string glyph
    property bool checked: false
    // A choice among a few (checked or not) instead of a plain action.
    property bool choice: false
    signal clicked()
    implicitWidth: button.implicitWidth
    implicitHeight: button.implicitHeight
    activeFocusOnTab: enabled
    Accessible.role: Accessible.Button
    Accessible.name: tip
    Accessible.checkable: choice
    Accessible.checked: choice && checked
    Accessible.onPressAction: if (enabled) clicked()
    Accessible.onToggleAction: if (enabled && choice) clicked()
    Keys.onPressed: (event) => {
        if (event.isAutoRepeat || (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)) return
        clicked()
        event.accepted = true
    }
    IconButton {
        id: button
        anchors.fill: parent
        tip: root.tip
        glyph: root.glyph
        checked: root.checked
        enabled: root.enabled
        onClicked: root.clicked()
    }
    FocusRing { control: root }
}
