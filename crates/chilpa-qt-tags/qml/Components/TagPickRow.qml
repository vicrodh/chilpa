import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A line that is picked, with the pointer or with Tab and Enter.
Rectangle {
    id: row
    property string text
    signal picked()

    implicitHeight: Metrics.button32
    radius: Metrics.radiusItem
    color: hover.hovered || activeFocus ? Theme.color.stateHover : "transparent"
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: text
    Accessible.focusable: true
    Accessible.onPressAction: row.picked()
    Keys.onPressed: event => {
        if (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter) return
        event.accepted = true
        if (!event.isAutoRepeat) row.picked()
    }
    FocusRing {}
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: row.picked() }
}
