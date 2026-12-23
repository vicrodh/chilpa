import QtQuick
import app.chilpa.kit
import app.chilpa.smart.lists
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Theme/SmartText.js" as SmartText

// The value of a rule, in whatever its operator asks for: a choice, some of
// them, a name of the library, several, a number or two. `edited` says the
// whole value, as the rules keep it.
Column {
    id: input
    property string field
    property string asks: "none"
    property string op
    property var value: ({ type: "none" })
    property var choices: []
    // The library has names for this field: they show while one is typed.
    property bool names: false
    signal edited(var value)

    readonly property string base: SmartText.baseOf(asks)
    readonly property bool range: asks.endsWith("_range")
    readonly property bool numeric: ["days", "date", "length", "float", "rate", "int"].indexOf(base) >= 0
    readonly property var list: value.type === "text_list" ? value.value : []
    property var offered: []
    spacing: Metrics.gap6

    function toggle(key) {
        const next = list.indexOf(key) >= 0 ? list.filter(one => one !== key) : list.concat([key])
        edited({ type: "text_list", value: next })
    }
    function add(name) {
        const said = name.trim()
        if (said !== "" && list.indexOf(said) < 0) edited({ type: "text_list", value: list.concat([said]) })
        words.text = ""
        offered = []
    }
    function take(name) {
        if (asks === "text_list") return add(name)
        words.text = name
        offered = []
        edited({ type: "text", value: name })
    }
    function writeWords() { if (!words.editing) words.text = asks === "text" ? value.value || "" : "" }
    onValueChanged: writeWords()
    onAsksChanged: { offered = []; writeWords() }
    onFieldChanged: offered = []
    Component.onCompleted: writeWords()

    SelectField {
        objectName: "smartChoice"
        visible: input.asks === "choice"
        width: Math.min(implicitWidth, input.width)
        options: input.choices.map(choice => choice.label)
        values: input.choices.map(choice => choice.key)
        value: input.value.type === "text" ? input.value.value : ""
        onPicked: key => input.edited({ type: "text", value: key })
    }
    Flow {
        visible: input.asks === "choices"
        width: input.width
        spacing: Metrics.gap6
        Repeater {
            model: input.asks === "choices" ? input.choices : []
            Chip {
                required property var modelData
                objectName: "smartChoiceChip"
                text: modelData.label
                active: input.list.indexOf(modelData.key) >= 0
                onClicked: input.toggle(modelData.key)
            }
        }
    }
    Flow {
        visible: input.asks === "text_list" && input.list.length > 0
        width: input.width
        spacing: Metrics.gap6
        Repeater {
            model: input.asks === "text_list" ? input.list : []
            PillButton {
                required property string modelData
                objectName: "smartName"
                compact: true
                text: modelData
                glyph: Icons.x
                glyphAfter: true
                maximumWidth: input.width
                onClicked: input.toggle(modelData)
            }
        }
    }
    TextField {
        id: words
        objectName: "smartWords"
        visible: input.asks === "text" || input.asks === "text_list"
        width: input.width
        height: Metrics.fieldHeightLarge
        placeholder: input.asks === "text_list" ? I18n.tr("Type a name and press Enter", I18n.rev) : ""
        onTextEdited: {
            if (input.asks === "text") input.edited({ type: "text", value: text })
            if (input.names) rest.restart()
        }
        onAccepted: if (input.asks === "text_list") input.add(text)
        // A name typed and left without Enter counts.
        onEditingFinished: if (input.asks === "text_list") input.add(text)
    }
    Timer {
        id: rest
        interval: SmartTheme.previewRest
        onTriggered: if (words.text.trim() !== "") SmartLists.findNames(input.field, words.text); else input.offered = []
    }
    Connections {
        target: SmartLists
        enabled: input.names && words.visible
        function onNamesFound(field, typed, names) {
            if (field === input.field && typed === words.text) input.offered = JSON.parse(names || "[]").filter(name => name !== typed && input.list.indexOf(name) < 0)
        }
    }
    Flow {
        visible: input.offered.length > 0 && words.visible
        width: input.width
        spacing: Metrics.gap6
        Repeater {
            model: input.offered
            Chip {
                required property string modelData
                objectName: "smartOffered"
                text: modelData
                onClicked: input.take(modelData)
            }
        }
    }
    Row {
        visible: input.numeric
        spacing: Metrics.gap8
        SmartNumberField {
            base: input.numeric ? input.base : "int"
            value: !input.numeric ? 0 : input.range ? (input.value.value || {}).from : input.value.value
            onEdited: n => input.edited(input.range ? { type: input.value.type, value: { from: n, to: input.value.value.to } }
                : { type: input.value.type, value: input.base === "date" && input.op === "after" ? SmartText.dayEnd(n) : n })
        }
        Text {
            visible: input.range
            anchors.verticalCenter: parent.verticalCenter
            text: "–"
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        SmartNumberField {
            visible: input.range
            base: input.numeric ? input.base : "int"
            value: input.range ? (input.value.value || {}).to : 0
            // A range of days holds its last one whole.
            onEdited: n => input.edited({ type: input.value.type, value: { from: input.value.value.from, to: input.base === "date" ? SmartText.dayEnd(n) : n } })
        }
    }
}
