import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The conversation about a list: the listener says what is wrong and the
// model takes out what does not fit and brings what does, searched the same
// way. What was said before stays in sight and goes with every correction.
Column {
    id: box
    // Earlier corrections, oldest first.
    property var corrections: []
    // What the model answered when it would not change the list.
    property string notice: ""
    property bool busy: false
    signal refine(string text)

    readonly property string text: field.text.trim()
    function send() {
        if (box.text === "" || box.busy) return
        box.refine(box.text)
        field.text = ""
    }

    spacing: Metrics.gap6

    Text {
        objectName: "slopRefineSaid"
        visible: box.corrections.length > 0
        width: box.width
        elide: Text.ElideRight
        text: I18n.trArgs("You said: {}", [box.corrections.map(said => "“" + said + "”").join(" · ")], I18n.rev)
        color: Theme.color.textSecondary
        font.pixelSize: Type.row
    }
    Text {
        objectName: "slopRefineNotice"
        visible: box.notice !== ""
        width: box.width
        wrapMode: Text.WordWrap
        // The plugin's own sentence is translated here; a model's suggestion
        // comes in the language the model answered in.
        text: box.notice === "The model only changes the list." ? I18n.tr("The model only changes the list.", I18n.rev) : box.notice
        color: Theme.color.statusWarning
        font.pixelSize: Type.row
    }
    Row {
        width: box.width
        spacing: Metrics.gap8
        TextField {
            id: field
            objectName: "slopRefineText"
            width: box.width - fix.width - Metrics.gap8 // derived: what the button leaves
            placeholder: I18n.tr("Not quite it? Tell the model what to change: no ballads, only women singers…", I18n.rev)
            onAccepted: box.send()
        }
        PillButton {
            id: fix
            objectName: "slopRefine"
            kind: "primary"
            glyph: Lucide.botMessageSquare
            iconFamily: Lucide.font
            enabled: !box.busy && box.text !== ""
            text: I18n.tr("Fix the list", I18n.rev)
            onClicked: box.send()
        }
    }
}
