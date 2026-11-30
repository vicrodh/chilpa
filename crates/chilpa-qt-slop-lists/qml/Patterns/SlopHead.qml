import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"

// The screen's head: its name, the model it asks, always in sight and
// chosen from the provider's list only while a new request is being
// written, what went wrong with the last command, and, over a finished
// list, the way to a new request.
Column {
    id: head
    property var doc: ({})
    // A new request is being written: the model can change.
    property bool choosing: false
    // Over a finished list: New request leads back; the list stays in Recent.
    property bool back: false
    property string backName: "slopHome"
    signal reset()
    signal model(string model)

    readonly property var options: doc.options || ({})
    // The provider's models, with the one in use among them.
    readonly property var models: {
        const listed = options.models || []
        const current = options.model || ""
        return current === "" || listed.indexOf(current) >= 0 ? listed : [current].concat(listed)
    }

    spacing: Metrics.gap12

    ScreenHead {
        width: head.width
        title: I18n.tr("AI Lists", I18n.rev)
        Text {
            visible: head.options.connected === true
            height: pick.height
            verticalAlignment: Text.AlignVCenter
            text: I18n.tr("AI Model:", I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        SelectField {
            id: pick
            objectName: "slopModel"
            visible: head.options.connected === true
            width: Math.min(wholeWidth, SlopTheme.modelSelect)
            options: head.models
            values: head.models
            value: head.options.model || ""
            enabled: head.choosing && head.models.length > 1
            opacity: enabled ? 1 : Metrics.disabledOpacity
            onPicked: value => { if (value !== head.options.model) head.model(value) }
        }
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
        glyph: Lucide.botPlus
        iconFamily: Lucide.font
        text: I18n.tr("New request", I18n.rev)
        onClicked: head.reset()
    }
}
