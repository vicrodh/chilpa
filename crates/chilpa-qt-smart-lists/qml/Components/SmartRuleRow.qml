import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Theme/SmartText.js" as SmartText

// One rule: what it asks about, how it compares, with what, and the button
// that takes it out. `edited` says the whole rule.
Item {
    id: row
    property var rule: ({ kind: "condition", field: "", op: "", value: { type: "none" } })
    // What a rule can be made of, as the bridge says it.
    property var fields: []
    signal edited(var rule)
    signal removed()

    readonly property var about: fields.find(one => one.key === rule.field) || ({ operators: [], choices: [] })
    readonly property var compares: about.operators.find(one => one.key === rule.op) || ({ asks: "none" })
    // The value goes under the rest when it has less room than it needs.
    readonly property bool stacked: width < SmartTheme.fieldWide + SmartTheme.operatorWide + SmartTheme.valueWide + away.width + Metrics.gap8 * 3 // derived: the columns and what is between them
    implicitHeight: stacked && value.visible ? value.y + value.height : Math.max(Metrics.fieldHeightLarge, value.visible ? value.height : 0)

    function ask(field, op, before, asksBefore) {
        const next = fields.find(one => one.key === field)
        const how = next.operators.find(one => one.key === op) || next.operators[0]
        const out = { kind: "condition", field: field, op: how.key, value: SmartText.carried(before, asksBefore, how.asks, field, how.key, next.choices) }
        if (field === "genre" && rule.exact && how.asks !== "none") out.exact = true
        edited(out)
    }

    SelectField {
        id: field
        objectName: "smartField"
        width: SmartTheme.fieldWide
        options: row.fields.map(one => one.label)
        values: row.fields.map(one => one.key)
        value: row.rule.field
        onPicked: key => { if (key !== row.rule.field) row.ask(key, row.rule.op, null, "") }
    }
    SelectField {
        id: operator
        objectName: "smartOperator"
        anchors.left: field.right
        anchors.leftMargin: Metrics.gap8
        width: SmartTheme.operatorWide
        options: row.about.operators.map(one => one.label)
        values: row.about.operators.map(one => one.key)
        value: row.rule.op
        onPicked: key => { if (key !== row.rule.op) row.ask(row.rule.field, key, row.rule.value, row.compares.asks) }
    }
    SmartValueInput {
        id: value
        objectName: "smartValue"
        visible: row.compares.asks !== "none"
        x: row.stacked ? 0 : operator.x + operator.width + Metrics.gap8
        y: row.stacked ? operator.height + Metrics.gap6 : 0
        width: (row.stacked ? row.width : away.x - x) - Metrics.gap8
        field: row.rule.field
        asks: row.compares.asks
        op: row.rule.op
        value: row.rule.value || ({ type: "none" })
        choices: row.about.choices
        names: row.about.names === true
        onEdited: next => row.edited(Object.assign({}, row.rule, { value: next }))
    }
    IconButton {
        id: away
        objectName: "smartRemoveRule"
        anchors.right: parent.right
        y: (Metrics.fieldHeightLarge - height) / 2 // derived: centred on the fields
        size: Metrics.button24
        glyph: Icons.x
        tip: I18n.tr("Remove rule", I18n.rev)
        onClicked: row.removed()
    }
}
