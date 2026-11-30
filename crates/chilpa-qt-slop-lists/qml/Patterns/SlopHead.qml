import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"

// The screen's head: its name, the model it asks and the way to change it,
// what went wrong with the last command, and, over a finished list, the way
// back to a new request.
Column {
    id: head
    property var doc: ({})
    // Over a finished list: New request leads back; the list stays in Recent.
    property bool back: false
    property string backName: "slopHome"
    signal reset()

    readonly property var options: doc.options || ({})

    spacing: Metrics.gap12

    ScreenHead {
        width: head.width
        title: I18n.tr("AI Lists", I18n.rev)
        Text {
            objectName: "slopModel"
            visible: head.options.connected === true
            text: head.options.model || ""
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        PillButton { visible: head.options.connected === true; kind: "ghost"; text: I18n.tr("Change", I18n.rev); onClicked: Navigation.goKey("settings", "plugins") }
    }
    Text {
        objectName: "slopError"
        visible: (head.doc.error || "") !== ""
        width: head.width
        wrapMode: Text.WordWrap
        text: head.doc.error || ""
        color: Theme.color.statusNegative
        font.pixelSize: Type.body
    }
    PillButton {
        objectName: head.backName
        visible: head.back
        kind: "ghost"
        glyph: Icons.chevronLeft
        text: I18n.tr("New request", I18n.rev)
        onClicked: head.reset()
    }
}
